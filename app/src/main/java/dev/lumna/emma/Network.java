package dev.lumna.emma;

import org.json.*;
import java.io.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.util.*;

final class Network {
    static String endpoint(String base, String suffix) throws IOException {
        URI uri;
        try { uri = URI.create(base); } catch (IllegalArgumentException e) { throw new IOException("URL inválida"); }
        String host=uri.getHost();
        if (host==null || uri.getUserInfo()!=null || uri.getQuery()!=null || uri.getFragment()!=null) throw new IOException("URL inválida");
        boolean local = host.equals("localhost") || host.equals("::1") || privateIpv4(host);
        if (!"https".equals(uri.getScheme()) && !("http".equals(uri.getScheme()) && local))
            throw new IOException("Use HTTPS, ou HTTP com IP privado da rede local");
        return base.replaceAll("/+$","")+suffix;
    }
    static boolean privateIpv4(String host) {
        if(!host.matches("[0-9]+\\.[0-9]+\\.[0-9]+\\.[0-9]+")) return false;
        String[] parts=host.split("\\."); int[] n=new int[4];
        try {
            for(int i=0;i<4;i++) {
                if(parts[i].length()>1 && parts[i].startsWith("0")) return false;
                n[i]=Integer.parseInt(parts[i]);if(n[i]>255) return false;
            }
        } catch(NumberFormatException e) {return false;}
        return n[0]==127 || n[0]==10 || (n[0]==192 && n[1]==168) || (n[0]==172 && n[1]>=16 && n[1]<=31);
    }
    static JSONObject post(String address, String token, JSONObject body, Map<String,String> extra) throws Exception {
        HttpURLConnection connection=(HttpURLConnection)new URL(endpoint(address,"")).openConnection();
        connection.setInstanceFollowRedirects(false);
        connection.setConnectTimeout(15_000); connection.setReadTimeout(90_000);
        connection.setRequestMethod("POST"); connection.setDoOutput(true);
        connection.setRequestProperty("Content-Type","application/json");
        connection.setRequestProperty("Accept","application/json, text/event-stream");
        if (!token.isEmpty()) connection.setRequestProperty("Authorization","Bearer "+token);
        for (var entry: extra.entrySet()) connection.setRequestProperty(entry.getKey(),entry.getValue());
        try {
            try(OutputStream stream=connection.getOutputStream()) { stream.write(body.toString().getBytes(StandardCharsets.UTF_8)); }
            int status=connection.getResponseCode();
            // Do not surface provider error bodies: they may echo credentials or private content.
            if(status<200 || status>=300) throw new IOException("Servidor respondeu HTTP "+status);
            JSONObject response;
            try(InputStream input=connection.getInputStream()) {
                if (String.valueOf(connection.getContentType()).contains("text/event-stream")) {
                    BufferedReader reader=new BufferedReader(new InputStreamReader(input,StandardCharsets.UTF_8));
                    StringBuilder event=new StringBuilder(); String line; int size=0;
                    response=new JSONObject();
                    while((line=reader.readLine())!=null) {
                        if ((size+=line.length())>4_000_000) throw new IOException("Resposta SSE muito grande");
                        if(line.startsWith("data:")) {
                            String payload=line.substring(5).trim();
                            if(!payload.isEmpty()) event.append(payload).append('\n');
                        }
                        if(line.isEmpty() && event.length()>0) {
                            JSONObject candidate=new JSONObject(event.toString()); event.setLength(0);
                            if((candidate.has("result") || candidate.has("error")) && candidate.optInt("id",-2)==body.optInt("id",-1)) { response=candidate; break; }
                        }
                    }
                    if(response.length()==0) throw new IOException("SSE sem resultado JSON-RPC");
                } else {
                    ByteArrayOutputStream bytes=new ByteArrayOutputStream(); byte[] buffer=new byte[8192]; int n;
                    while((n=input.read(buffer))!=-1) { if(bytes.size()+n>4_000_000) throw new IOException("Resposta muito grande"); bytes.write(buffer,0,n); }
                    response=new JSONObject(bytes.toString(StandardCharsets.UTF_8.name()));
                }
            }
            String session=connection.getHeaderField("Mcp-Session-Id");
            if(session!=null) Store.put(response,"_session",session);
            return response;
        } finally { connection.disconnect(); }
    }
    static JSONObject chat(JSONObject agent, JSONArray messages, JSONArray tools) throws Exception {
        if(agent.optString("model").isEmpty() || agent.optString("url").isEmpty()) throw new IOException("Configure o endereço e o modelo em Agentes");
        JSONObject body=Store.j("model",agent.getString("model"),"messages",messages,"stream",false);
        if(tools.length()>0) { Store.put(body,"tools",tools); Store.put(body,"tool_choice","auto"); }
        JSONObject result=post(endpoint(agent.getString("url"),"/chat/completions"),agent.optString("key"),body,Collections.emptyMap());
        JSONObject message=result.getJSONArray("choices").getJSONObject(0).getJSONObject("message");
        JSONObject clean=Store.j("role","assistant","content",message.opt("content"));
        if(message.has("tool_calls")) Store.put(clean,"tool_calls",message.getJSONArray("tool_calls"));
        return clean;
    }
    /** MCP 2025-11-25 JSON/SSE requests; no stdio, OAuth or server-initiated requests. */
    static final class Mcp {
        final String url,token;
        String session="";
        int id=0;
        Mcp(String url,String token) { this.url=url; this.token=token; }
        JSONObject rpc(String method,JSONObject params,boolean notification) throws Exception {
            JSONObject body=Store.j("jsonrpc","2.0","method",method,"params",params);
            if(!notification) Store.put(body,"id",++id);
            Map<String,String> headers=new HashMap<>(); headers.put("MCP-Protocol-Version","2025-11-25");
            if(!session.isEmpty()) headers.put("Mcp-Session-Id",session);
            if(notification) { notifyInitialized(body,headers); return new JSONObject(); }
            JSONObject response=post(url,token,body,headers);
            if(response.has("_session")) session=response.getString("_session");
            if(response.has("error")) throw new IOException("Erro JSON-RPC no servidor MCP");
            if(response.optInt("id",-1)!=id) throw new IOException("ID MCP divergente");
            return response.getJSONObject("result");
        }
        void notifyInitialized(JSONObject body,Map<String,String> headers) throws Exception {
            HttpURLConnection c=(HttpURLConnection)new URL(endpoint(url,"")).openConnection();
            c.setRequestMethod("POST"); c.setDoOutput(true); c.setInstanceFollowRedirects(false);
            c.setConnectTimeout(15_000); c.setReadTimeout(15_000);
            c.setRequestProperty("Content-Type","application/json"); c.setRequestProperty("Accept","application/json, text/event-stream");
            if(!token.isEmpty()) c.setRequestProperty("Authorization","Bearer "+token);
            for(var entry:headers.entrySet()) c.setRequestProperty(entry.getKey(),entry.getValue());
            try {
                try(OutputStream out=c.getOutputStream()) { out.write(body.toString().getBytes(StandardCharsets.UTF_8)); }
                if(c.getResponseCode()<200 || c.getResponseCode()>=300) throw new IOException("Inicialização MCP recusada");
            } finally { c.disconnect(); }
        }
        JSONArray tools() throws Exception {
            JSONObject result=rpc("initialize",Store.j("protocolVersion","2025-11-25","capabilities",new JSONObject(),"clientInfo",Store.j("name","Emma","version","0.1.0")),false);
            if(!"2025-11-25".equals(result.optString("protocolVersion"))) throw new IOException("MCP exige protocolo 2025-11-25 nesta versão");
            rpc("notifications/initialized",new JSONObject(),true);
            JSONArray tools=new JSONArray(); String cursor="";
            for(int page=0;page<10;page++) {
                JSONObject list=rpc("tools/list",cursor.isEmpty()?new JSONObject():Store.j("cursor",cursor),false);
                JSONArray items=list.getJSONArray("tools");
                for(int i=0;i<items.length();i++) { if(tools.length()>=100) throw new IOException("MCP: limite de 100 ferramentas"); tools.put(items.getJSONObject(i)); }
                cursor=list.optString("nextCursor"); if(cursor.isEmpty()) return tools;
            }
            throw new IOException("MCP: paginação excedida");
        }
    }
}
