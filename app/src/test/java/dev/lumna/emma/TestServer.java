package dev.lumna.emma;

import java.io.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.util.*;

/** Minimal loopback HTTP fixture; uses only Java APIs also visible to Android test compilation. */
final class TestServer {
    interface Handler { void handle(Exchange exchange) throws Exception; }
    final ServerSocket socket;
    final Map<String,Handler> handlers=new HashMap<>();
    volatile boolean running;
    Thread thread;
    private TestServer(InetSocketAddress address) throws IOException {socket=new ServerSocket();socket.bind(address);}
    static TestServer create(InetSocketAddress address,int ignored) throws IOException {return new TestServer(address);}
    void createContext(String path,Handler handler) {handlers.put(path,handler);}
    InetSocketAddress getAddress(){return (InetSocketAddress)socket.getLocalSocketAddress();}
    void start(){running=true;thread=new Thread(()->{
        while(running) {
            try(Socket client=socket.accept()) {
                client.setSoTimeout(5000);Exchange exchange=new Exchange(client);
                Handler handler=handlers.get(exchange.path);
                try {if(handler==null) exchange.sendResponseHeaders(404,-1); else handler.handle(exchange);}
                catch(Throwable e){if(!exchange.sent)exchange.sendResponseHeaders(500,-1);}
                finally{exchange.close();}
            }catch(IOException e){if(running) throw new RuntimeException(e);}
        }
    },"test-http");thread.setDaemon(true);thread.start();}
    void stop(int ignored){running=false;try{socket.close();if(thread!=null)thread.join(1000);}catch(Exception ignoredException){}}
    static final class Headers extends HashMap<String,String> {
        void set(String key,String value){put(key.toLowerCase(Locale.ROOT),value);}
        String getFirst(String key){return get(key.toLowerCase(Locale.ROOT));}
    }
    static final class Exchange {
        final Socket socket;
        final String path;
        final Headers requestHeaders=new Headers(),responseHeaders=new Headers();
        final ByteArrayInputStream requestBody;
        final OutputStream responseBody;
        boolean sent;
        Exchange(Socket socket) throws IOException {
            this.socket=socket;InputStream in=new BufferedInputStream(socket.getInputStream());
            String request=line(in);path=request.split(" ")[1];String header;
            while(!(header=line(in)).isEmpty()) {int colon=header.indexOf(':');if(colon>=0)requestHeaders.set(header.substring(0,colon),header.substring(colon+1).trim());}
            int length=Integer.parseInt(requestHeaders.getOrDefault("content-length","0"));if(length>4_000_000)throw new IOException("too big");
            byte[] body=new byte[length];int position=0;while(position<length){int n=in.read(body,position,length-position);if(n<0)throw new EOFException();position+=n;}
            requestBody=new ByteArrayInputStream(body);responseBody=socket.getOutputStream();
        }
        InputStream getRequestBody(){return requestBody;}
        OutputStream getResponseBody(){return responseBody;}
        Headers getRequestHeaders(){return requestHeaders;}
        Headers getResponseHeaders(){return responseHeaders;}
        void sendResponseHeaders(int status,long length) throws IOException {
            sent=true;StringBuilder header=new StringBuilder("HTTP/1.1 "+status+" Response\r\nContent-Length: "+Math.max(0,length)+"\r\nConnection: close\r\n");
            for(var item:responseHeaders.entrySet())header.append(item.getKey()).append(": ").append(item.getValue()).append("\r\n");
            responseBody.write(header.append("\r\n").toString().getBytes(StandardCharsets.US_ASCII));
        }
        void close(){try{responseBody.flush();socket.close();}catch(IOException ignored){}}
        static String line(InputStream input) throws IOException {
            ByteArrayOutputStream bytes=new ByteArrayOutputStream();int c;
            while((c=input.read())!=-1 && c!='\n'){if(c!='\r')bytes.write(c);if(bytes.size()>16_000)throw new IOException("Header too long");}
            if(c<0)throw new EOFException();return bytes.toString(StandardCharsets.US_ASCII.name());
        }
    }
}
