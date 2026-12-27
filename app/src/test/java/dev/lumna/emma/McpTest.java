package dev.lumna.emma;

import org.json.*;
import org.junit.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.atomic.AtomicInteger;
import static org.junit.Assert.*;

public class McpTest {
    private TestServer server;
    private final AtomicInteger listed=new AtomicInteger();
    private final AtomicInteger initialized=new AtomicInteger();
    private String url;
    @Before public void setup() throws Exception {
        server=TestServer.create(new InetSocketAddress("127.0.0.1",0),0);
        server.createContext("/mcp",exchange->{
            try {
                JSONObject request=new JSONObject(new String(exchange.getRequestBody().readAllBytes(),StandardCharsets.UTF_8));
                String method=request.getString("method");JSONObject result;
                if(method.equals("initialize")) {
                    result=Store.j("protocolVersion","2025-11-25","capabilities",Store.j("tools",new JSONObject()),"serverInfo",Store.j("name","mock","version","1"));
                    exchange.getResponseHeaders().set("Mcp-Session-Id","session-test");
                } else {
                    assertEquals("session-test",exchange.getRequestHeaders().getFirst("Mcp-Session-Id"));
                    if(method.equals("notifications/initialized")) {initialized.incrementAndGet();exchange.sendResponseHeaders(202,-1);exchange.close();return;}
                    if(method.equals("tools/list")) {
                        int page=listed.incrementAndGet();
                        if(page==1) result=Store.j("tools",new JSONArray().put(Store.j("name","echo","inputSchema",Store.j("type","object","properties",new JSONObject()))),"nextCursor","page2");
                        else {assertEquals("page2",request.getJSONObject("params").getString("cursor"));result=Store.j("tools",new JSONArray());}
                    } else result=Store.j("content",new JSONArray().put(Store.j("type","text","text","ok")),"isError",false);
                }
                JSONObject response=Store.j("jsonrpc","2.0","id",request.getInt("id"),"result",result);
                boolean sse=method.equals("tools/call");
                // Empty priming event and unrelated notification must not break result parsing.
                String wire=sse?"id: 1\ndata:\n\nevent: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/message\"}\n\ndata: "+response+"\n\n":response.toString();
                byte[] bytes=wire.getBytes(StandardCharsets.UTF_8);
                exchange.getResponseHeaders().set("Content-Type",sse?"text/event-stream":"application/json");exchange.sendResponseHeaders(200,bytes.length);exchange.getResponseBody().write(bytes);exchange.close();
            }catch(Exception e){exchange.sendResponseHeaders(500,-1);exchange.close();}
        });server.start();url="http://127.0.0.1:"+server.getAddress().getPort()+"/mcp";
    }
    @After public void cleanup(){server.stop(0);}
    @Test public void initializesSessionsPaginatesAndParsesSse() throws Exception {
        Network.Mcp client=new Network.Mcp(url,"");JSONArray tools=client.tools();
        assertEquals(1,tools.length());assertEquals(2,listed.get());assertEquals(1,initialized.get());
        JSONObject result=client.rpc("tools/call",Store.j("name","echo","arguments",new JSONObject()),false);
        assertEquals("ok",result.getJSONArray("content").getJSONObject(0).getString("text"));
    }
}
