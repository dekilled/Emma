package dev.lumna.emma.core;

import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.*;
import java.util.function.BooleanSupplier;

public final class Terminal {
    public static String run(String shell, File directory, String command, BooleanSupplier cancelled) throws Exception {
        if(cancelled.getAsBoolean()) return "Cancelado; comando não iniciado";
        Process process=new ProcessBuilder(shell,"-c",command).directory(directory).redirectErrorStream(true).start();
        ByteArrayOutputStream output=new ByteArrayOutputStream();
        Thread reader=new Thread(() -> {
            try(InputStream in=process.getInputStream()) {
                byte[] buffer=new byte[4096]; int size;
                while((size=in.read(buffer))!=-1) {
                    synchronized(output) {
                        int count=Math.min(size,Math.max(0,32_000-output.size()));
                        output.write(buffer,0,count);
                        if(count<size) { process.destroyForcibly(); break; }
                    }
                }
            } catch(IOException ignored) { /* process may be cancelled */ }
        },"emma-output");
        reader.setDaemon(true); reader.start();
        long deadline=System.nanoTime()+TimeUnit.SECONDS.toNanos(20);
        String status="";
        try {
            while(!process.waitFor(100,TimeUnit.MILLISECONDS)) {
                if(cancelled.getAsBoolean()) { status="Cancelado"; break; }
                if(System.nanoTime()>deadline) { status="Tempo limite de 20 segundos"; break; }
            }
        } finally {
            if(process.isAlive()) process.destroyForcibly();
            reader.join(500);
        }
        synchronized(output) {
            return (status.isEmpty()?"Exit code: "+(process.isAlive()? -1:process.exitValue()):status)+"\n"+output.toString(StandardCharsets.UTF_8.name())+
                (output.size()>=32_000?"\n[Saída limitada a 32 KB; processo interrompido]":"");
        }
    }
}
