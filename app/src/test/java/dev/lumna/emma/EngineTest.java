package dev.lumna.emma;

import org.json.*;
import org.junit.*;
import org.junit.rules.TemporaryFolder;
import java.io.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.*;
import java.util.concurrent.atomic.*;
import static org.junit.Assert.*;

public class EngineTest {
    @Rule public TemporaryFolder temporary=new TemporaryFolder();
    private TestServer server;
    private Engine engine;
    private final AtomicInteger requests=new AtomicInteger();
    private final AtomicReference<String> secondRequest=new AtomicReference<>();
    private final AtomicReference<JSONObject> firstReply=new AtomicReference<>();
    private final AtomicBoolean holdChatWork=new AtomicBoolean();
    private final AtomicReference<String> followupContext=new AtomicReference<>();
    @Before public void setup() throws Exception {
        server=TestServer.create(new InetSocketAddress("127.0.0.1",0),0);
        server.createContext("/v1/chat/completions",exchange->{
            String body=new String(exchange.getRequestBody().readAllBytes(),StandardCharsets.UTF_8);
            int number=requests.incrementAndGet();
            JSONObject message;
            if(number==1 && firstReply.get()!=null) message=firstReply.get();
            else if(holdChatWork.get() && body.contains("\"name\":\"write_file\"")) message=Store.j("role","assistant","content",JSONObject.NULL,"tool_calls",new JSONArray().put(Store.j("id","pending_write","type","function","function",Store.j("name","write_file","arguments",Store.j("path","src/result.txt","content","resultado").toString()))));
            else if(holdChatWork.get()) {followupContext.set(body);message=Store.j("role","assistant","content",body.contains("Qual arquivo")?"A escrita de result.txt aguarda sua decisão.":"Para a calculadora, vou separar a entrada da avaliação das operações.");}
            else if(number==1) message=Store.j("role","assistant","content",JSONObject.NULL,"tool_calls",new JSONArray().put(Store.j("id","call_1","type","function","function",Store.j("name","write_file","arguments",Store.j("path","src/result.txt","content","resultado").toString()))));
            else {secondRequest.set(body);message=Store.j("role","assistant","content","Arquivo criado; validação adicional pendente.");}
            byte[] response=Store.j("choices",new JSONArray().put(Store.j("message",message))).toString().getBytes(StandardCharsets.UTF_8);
            exchange.getResponseHeaders().set("Content-Type","application/json");exchange.sendResponseHeaders(200,response.length);exchange.getResponseBody().write(response);exchange.close();
        });server.start();
        JSONObject agent=Store.j("id","emma","name","Emma","url","http://127.0.0.1:"+server.getAddress().getPort()+"/v1","model","test-model","prompt","Teste","level",1);
        engine=new Engine(new Store(temporary.newFolder("app")),new JSONArray().put(agent));
    }
    @After public void cleanup() {engine.cancel();engine.worker.shutdownNow();engine.coordinator.shutdownNow();server.stop(0);}
    private Engine.Pending pending() throws Exception {
        long end=System.nanoTime()+TimeUnit.SECONDS.toNanos(5);
        while(engine.pending==null && System.nanoTime()<end) Thread.sleep(10);
        assertNotNull("Missing approval",engine.pending);return engine.pending;
    }
    private void finished() throws Exception {
        long end=System.nanoTime()+TimeUnit.SECONDS.toNanos(5);
        while(engine.busy && System.nanoTime()<end) Thread.sleep(10);
        assertFalse("Run did not finish",engine.busy);
    }
    @Test public void loopWaitsForApprovalAndReturnsEvidenceToModel() throws Exception {
        Store.put(engine.agent("emma"),"confirmWrites",true);
        engine.send("Crie um arquivo",null);
        Engine.Pending permission=pending();assertFalse(new File(engine.workspace.root(),"src/result.txt").exists());
        permission.result.complete("allow");finished();
        assertEquals("resultado",engine.workspace.read("src/result.txt"));
        assertEquals(2,requests.get());assertTrue(secondRequest.get().contains("call_1"));assertTrue(secondRequest.get().contains("Arquivo salvo"));
        assertEquals("assistant",engine.messages().getJSONObject(engine.messages().length()-1).getString("role"));
    }
    @Test public void deniedWriteDoesNotCreateFile() throws Exception {
        Store.put(engine.agent("emma"),"confirmWrites",true);
        engine.send("Crie arquivo",null);pending().result.complete(null);finished();
        assertFalse(new File(engine.workspace.root(),"src/result.txt").exists());assertTrue(secondRequest.get().contains("Escrita negada"));
    }
    @Test public void cancellationWhilePendingPreventsWrite() throws Exception {
        Store.put(engine.agent("emma"),"confirmWrites",true);
        engine.send("Crie arquivo",null);pending();engine.cancel();finished();
        assertFalse(new File(engine.workspace.root(),"src/result.txt").exists());assertEquals(1,requests.get());
    }
    @Test public void defaultWritesCompleteWithoutPermissionPopup() throws Exception {
        // Also covers previously saved agents that have no confirmWrites property.
        assertFalse(engine.agent("emma").has("confirmWrites"));
        engine.send("Crie um arquivo no projeto",null);finished();
        assertNull(engine.pending);assertEquals("resultado",engine.workspace.read("src/result.txt"));
        assertEquals(2,requests.get());assertTrue(secondRequest.get().contains("Arquivo salvo"));
    }
    @Test(timeout=5000) public void repeatedProjectWritesDoNotAskAgain() throws Exception {
        JSONObject agent=engine.agent("emma");
        engine.tool("write_file",Store.j("path","historia/capitulo.md","content","Primeira versão"),agent,1,0,null,new JSONArray());
        engine.tool("write_file",Store.j("path","historia/capitulo.md","content","Versão revisada"),agent,1,0,null,new JSONArray());
        engine.tool("write_file",Store.j("path","historia/notas.md","content","Notas"),agent,1,0,null,new JSONArray());
        assertNull(engine.pending);assertEquals("Versão revisada",engine.workspace.read("historia/capitulo.md"));
        assertTrue(engine.workspace.read("CATALOGO.md").contains("historia/notas.md"));
    }
    @Test public void readonlyLevelStillRejectsAutomaticWrites() throws Exception {
        try{engine.tool("write_file",Store.j("path","blocked.txt","content","não salvar"),engine.agent("emma"),0,0,null,new JSONArray());fail();}
        catch(IOException expected){ }
        assertNull(engine.pending);assertFalse(new File(engine.workspace.root(),"blocked.txt").exists());
    }
    @Test public void automaticWritesStayInsideProject() throws Exception {
        try{engine.tool("write_file",Store.j("path","../escape.txt","content","não salvar"),engine.agent("emma"),1,0,null,new JSONArray());fail();}
        catch(IOException expected){ }
        assertNull(engine.pending);assertFalse(new File(engine.workspace.root().getParentFile(),"escape.txt").exists());
    }
    @Test public void delegatedAgentCannotDisableParentsWriteConfirmation() throws Exception {
        JSONObject parent=engine.agent("emma");Store.put(parent,"confirmWrites",true);
        JSONObject child=Store.obj(parent.toString());Store.put(child,"id","child");Store.put(child,"name","Child");Store.put(child,"confirmWrites",false);engine.agents.put(child);
        engine.callsLeft=18;engine.toolsLeft=36;
        Future<String> result=engine.worker.submit(()->engine.tool("delegate_agent",Store.j("agent_id","child","task","Crie um arquivo"),parent,1,0,null,new JSONArray()));
        Engine.Pending permission=pending();assertFalse(new File(engine.workspace.root(),"src/result.txt").exists());
        permission.result.complete(null);result.get(5,TimeUnit.SECONDS);
        assertFalse(new File(engine.workspace.root(),"src/result.txt").exists());
        assertFalse(child.getBoolean("confirmWrites"));assertTrue(secondRequest.get().contains("Escrita negada"));
    }
    @Test public void storyCanBeDeliveredDirectlyWithoutFilesOrQuestions() throws Exception {
        String continuity=engine.workspace.read("historia/CONTINUIDADE.md");
        String catalog=engine.workspace.read("CATALOGO.md");
        firstReply.set(Store.j("role","assistant","content","A viajante abriu a janela e viu duas luas sobre o mar."));
        engine.send("Escreva uma história curta para mim",null);finished();
        assertNull(engine.pending);assertEquals(1,requests.get());
        assertTrue(engine.messages().getJSONObject(1).getString("content").contains("duas luas"));
        assertEquals(continuity,engine.workspace.read("historia/CONTINUIDADE.md"));
        assertEquals(catalog,engine.workspace.read("CATALOGO.md"));
    }
    @Test public void terminalStillRequiresSeparateApproval() throws Exception {
        JSONObject agent=engine.agent("emma");Store.put(agent,"level",2);
        Future<String> result=engine.worker.submit(()->engine.tool("terminal",Store.j("command","touch must-not-run"),agent,2,0,null,new JSONArray()));
        Engine.Pending permission=pending();assertEquals("Permitir terminal?",permission.title);
        permission.result.complete(null);assertTrue(result.get(5,TimeUnit.SECONDS).contains("negado"));
        assertFalse(new File(engine.workspace.root(),"must-not-run").exists());
    }
    @Test public void permissionEnforcedEvenIfModelNamesUnavailableTool() throws Exception {
        try{engine.tool("terminal",Store.j("command","touch bad"),engine.agent("emma"),0,0,null,new JSONArray());fail();}catch(IOException expected){ }
        assertNull(engine.pending);
    }
    @Test public void interruptedToolCallsAreClosedWithoutReplay() throws Exception {
        JSONArray transcript=new JSONArray().put(Store.j("role","assistant","tool_calls",new JSONArray().put(Store.j("id","pending_call"))));
        Engine.repairInterrupted(transcript);assertEquals(2,transcript.length());
        assertEquals("pending_call",transcript.getJSONObject(1).getString("tool_call_id"));
        Engine.repairInterrupted(transcript);assertEquals(2,transcript.length());
    }
    @Test public void reusedToolIdsFromOlderTurnsDoNotHideInterruption() throws Exception {
        JSONArray transcript=new JSONArray()
            .put(Store.j("role","assistant","tool_calls",new JSONArray().put(Store.j("id","same_id"))))
            .put(Store.j("role","tool","tool_call_id","same_id","content","older result"))
            .put(Store.j("role","user","content","new turn"))
            .put(Store.j("role","assistant","tool_calls",new JSONArray().put(Store.j("id","same_id"))));
        Engine.repairInterrupted(transcript);
        assertEquals(5,transcript.length());
        assertTrue(transcript.getJSONObject(4).getString("content").contains("interrompida"));
    }
    @Test public void configAndProjectSurviveReload() throws Exception {
        engine.workspace.write("src/persist.txt","persistido");
        Engine restored=new Engine(new Store(engine.store.root),engine.agents);
        try{assertEquals(engine.project,restored.project);assertEquals("persistido",restored.workspace.read("src/persist.txt"));}finally{restored.worker.shutdownNow();}
    }
    @Test public void validatesCleartextEndpoints() throws Exception {
        assertTrue(Network.endpoint("http://192.168.1.3:11434/v1","").contains("192.168"));
        for(String url:new String[]{"http://example.com/v1","http://192.168.attacker.com/v1","http://192.168.999.1/v1","https://user:pass@example.com/v1","ftp://localhost/test"}) {
            try{Network.endpoint(url,"");fail(url);}catch(IOException expected){ }
        }
    }
    @Test public void queuedCodeWaitsForCurrentPermissionAndRunsNext() throws Exception {
        Store.put(engine.agent("emma"),"confirmWrites",true);
        engine.send("Primeira tarefa",null);
        Engine.Pending approval=pending();
        engine.enqueue("Segunda tarefa");
        assertEquals(1,engine.queued().length());
        assertEquals(1,requests.get());
        approval.result.complete("allow");
        finished();
        assertEquals(3,requests.get());
        assertEquals(0,engine.queued().length());
        assertTrue(secondRequest.get().contains("Segunda tarefa"));
    }
    @Test public void projectCoordinatorCanReplyWhileToolAwaitsApproval() throws Exception {
        Store.put(engine.agent("emma"),"confirmWrites",true);
        engine.send("Construa o projeto",null,true);
        Engine.Pending approval=pending();
        engine.coordinate("Use tema escuro");
        engine.coordinator.submit(()->{}).get(5,TimeUnit.SECONDS);
        assertTrue(engine.busy);
        assertEquals(2,engine.discussion().length());
        assertSame(approval,engine.pending);
        approval.result.complete("allow");
        finished();
        assertTrue(secondRequest.get().contains("Use tema escuro"));
    }
    @Test public void chatAssignmentsReturnWorkerResultToChat() throws Exception {
        holdChatWork.set(true);
        Store.put(engine.agent("emma"),"confirmWrites",true);
        firstReply.set(Store.j("role","assistant","content",JSONObject.NULL,"tool_calls",new JSONArray().put(
            Store.j("id","task1","type","function","function",Store.j("name","assign_task","arguments",Store.j("task","Construa a calculadora em result.txt").toString())))));
        engine.chat("Faça uma calculadora",null);
        engine.coordinator.submit(()->{}).get(5,TimeUnit.SECONDS);
        Engine.Pending wait=pending();
        assertTrue(engine.chatHistory().getJSONObject(1).getString("content").contains("avaliação"));
        assertTrue(followupContext.get().contains("task1"));
        engine.chat("Qual arquivo você está alterando?",null);
        engine.coordinator.submit(()->{}).get(5,TimeUnit.SECONDS);
        assertTrue(followupContext.get().contains("Permitir escrita?"));
        assertTrue(followupContext.get().contains("result.txt"));
        assertTrue(engine.chatHistory().getJSONObject(3).getString("content").contains("aguarda"));
        assertSame(wait,engine.pending);
        holdChatWork.set(false);
        wait.result.complete("allow");
        engine.worker.submit(()->{}).get(5,TimeUnit.SECONDS);
        assertTrue(engine.chatHistory().getJSONObject(4).getString("content").contains("validação"));
    }
    @Test public void schemaHidesRestrictedTools() throws Exception {
        String low=engine.schemas(0,0,new JSONArray()).toString();assertFalse(low.contains("write_file"));assertFalse(low.contains("terminal"));
        String high=engine.schemas(2,0,new JSONArray()).toString();assertTrue(high.contains("terminal"));assertTrue(high.contains("create_tool"));
    }
}
