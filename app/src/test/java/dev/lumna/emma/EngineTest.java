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
    @Before public void setup() throws Exception {
        server=TestServer.create(new InetSocketAddress("127.0.0.1",0),0);
        server.createContext("/v1/chat/completions",exchange->{
            String body=new String(exchange.getRequestBody().readAllBytes(),StandardCharsets.UTF_8);
            int number=requests.incrementAndGet();
            JSONObject message;
            if(number==1) message=Store.j("role","assistant","content",JSONObject.NULL,"tool_calls",new JSONArray().put(Store.j("id","call_1","type","function","function",Store.j("name","write_file","arguments",Store.j("path","src/result.txt","content","resultado").toString()))));
            else {secondRequest.set(body);message=Store.j("role","assistant","content","Arquivo criado; validação adicional pendente.");}
            byte[] response=Store.j("choices",new JSONArray().put(Store.j("message",message))).toString().getBytes(StandardCharsets.UTF_8);
            exchange.getResponseHeaders().set("Content-Type","application/json");exchange.sendResponseHeaders(200,response.length);exchange.getResponseBody().write(response);exchange.close();
        });server.start();
        JSONObject agent=Store.j("id","emma","name","Emma","url","http://127.0.0.1:"+server.getAddress().getPort()+"/v1","model","test-model","prompt","Teste","level",1);
        engine=new Engine(new Store(temporary.newFolder("app")),new JSONArray().put(agent));
    }
    @After public void cleanup() {engine.cancel();engine.worker.shutdownNow();server.stop(0);}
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
        engine.send("Crie um arquivo",null);
        Engine.Pending permission=pending();assertFalse(new File(engine.workspace.root(),"src/result.txt").exists());
        permission.result.complete("allow");finished();
        assertEquals("resultado",engine.workspace.read("src/result.txt"));
        assertEquals(2,requests.get());assertTrue(secondRequest.get().contains("call_1"));assertTrue(secondRequest.get().contains("Arquivo salvo"));
        assertEquals("assistant",engine.messages().getJSONObject(engine.messages().length()-1).getString("role"));
    }
    @Test public void deniedWriteDoesNotCreateFile() throws Exception {
        engine.send("Crie arquivo",null);pending().result.complete(null);finished();
        assertFalse(new File(engine.workspace.root(),"src/result.txt").exists());assertTrue(secondRequest.get().contains("Escrita negada"));
    }
    @Test public void cancellationWhilePendingPreventsWrite() throws Exception {
        engine.send("Crie arquivo",null);pending();engine.cancel();finished();
        assertFalse(new File(engine.workspace.root(),"src/result.txt").exists());assertEquals(1,requests.get());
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
    @Test public void schemaHidesRestrictedTools() throws Exception {
        String low=engine.schemas(0,0,new JSONArray()).toString();assertFalse(low.contains("write_file"));assertFalse(low.contains("terminal"));
        String high=engine.schemas(2,0,new JSONArray()).toString();assertTrue(high.contains("terminal"));assertTrue(high.contains("create_tool"));
    }
}
