package dev.lumna.emma.core;

import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.regex.*;

/** Confines built-in file tools. Shell and remote MCP are separate trust boundaries. */
public final class Workspace {
    private final File root;
    public Workspace(File root) throws IOException {
        this.root = root.getCanonicalFile();
        if (!this.root.isDirectory() && !this.root.mkdirs()) throw new IOException("Não foi possível criar o projeto");
    }
    public File root() { return root; }
    public File resolve(String relative) throws IOException {
        if (relative == null || relative.trim().isEmpty() || new File(relative).isAbsolute())
            throw new IOException("Informe um caminho relativo ao projeto");
        File file = new File(root, relative).getCanonicalFile();
        if (!file.toPath().startsWith(root.toPath()) || file.equals(root))
            throw new IOException("Caminho fora do projeto");
        return file;
    }
    public String read(String path) throws IOException {
        File file = resolve(path);
        if (file.length() > 512_000) throw new IOException("Arquivo maior que 512 KB");
        return new String(Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8);
    }
    public synchronized void write(String path, String content) throws IOException {
        writeRaw(path,content);
        refreshCatalog();
    }
    public synchronized void refreshCatalog() throws IOException {
        String marker="\n<!-- EMMA:INVENTARIO -->";
        String content=resolve("CATALOGO.md").exists()?read("CATALOGO.md"):"# Catálogo do projeto\n";
        int start=content.indexOf(marker);
        if(start>=0) content=content.substring(0,start);
        StringBuilder inventory=new StringBuilder(content).append(marker).append("\n## Arquivos locais (atualizado automaticamente)\n\n");
        for(String file:files()) inventory.append("- ").append(file).append('\n');
        writeRaw("CATALOGO.md",inventory.toString());
    }
    private void writeRaw(String path, String content) throws IOException {
        if (content.getBytes(StandardCharsets.UTF_8).length > 512_000) throw new IOException("Limite de 512 KB por arquivo");
        File target = resolve(path);
        Files.createDirectories(target.getParentFile().toPath());
        // Recheck after parent creation, including symbolic link parents.
        target = resolve(path);
        Path tmp = Files.createTempFile(target.getParentFile().toPath(), ".emma-", ".tmp");
        try {
            Files.write(tmp, content.getBytes(StandardCharsets.UTF_8));
            Files.move(tmp, target.toPath(), StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE);
        } finally { Files.deleteIfExists(tmp); }
    }
    public List<String> files() throws IOException {
        List<String> result = new ArrayList<>();
        try (var walk = Files.walk(root.toPath(), 10)) {
            walk.filter(p -> Files.isRegularFile(p, LinkOption.NOFOLLOW_LINKS))
                .filter(p -> !p.getFileName().toString().startsWith("."))
                .filter(p -> !p.toString().contains(File.separator + "."))
                .limit(250).forEach(p -> result.add(root.toPath().relativize(p).toString()));
        }
        Collections.sort(result);
        return result;
    }
    public String search(String query) throws IOException {
        Set<String> words = new HashSet<>();
        Matcher matcher = Pattern.compile("[\\p{L}\\p{N}_]{3,}").matcher(query.toLowerCase(Locale.ROOT));
        while (matcher.find()) words.add(matcher.group());
        List<Map.Entry<Integer,String>> hits = new ArrayList<>();
        int budget = 2_000_000;
        for (String path : files()) {
            if (!path.matches("(?i).+\\.(md|txt|json|java|kt|js|ts|py|html|css|xml|yaml|yml|c|h|cpp)$")) continue;
            File file = resolve(path);
            if (file.length() > 512_000 || (budget -= (int)file.length()) < 0) continue;
            String text = read(path);
            for (int start = 0; start < text.length(); start += 1000) {
                String chunk = text.substring(start, Math.min(start + 1400, text.length()));
                String lower = chunk.toLowerCase(Locale.ROOT);
                int score = 0;
                for (String word : words) if (lower.contains(word)) score++;
                if (score > 0) hits.add(new AbstractMap.SimpleEntry<>(score, "[" + path + ": caractere " + start + "]\n" + chunk));
            }
        }
        hits.sort((a,b) -> Integer.compare(b.getKey(), a.getKey()));
        StringBuilder result = new StringBuilder();
        for (int i = 0; i < Math.min(5, hits.size()); i++) result.append(hits.get(i).getValue()).append("\n\n");
        return result.length() == 0 ? "Nenhum trecho encontrado." : result.toString();
    }
}
