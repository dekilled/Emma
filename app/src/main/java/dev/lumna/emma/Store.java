package dev.lumna.emma;

import android.content.Context;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import dev.lumna.emma.core.Workspace;
import org.json.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.security.KeyStore;
import javax.crypto.*;
import javax.crypto.spec.GCMParameterSpec;

final class Store {
    final File root;
    Store(Context context) { root = context.getFilesDir(); }
    Store(File root) { this.root=root; }
    static JSONObject obj(String value) {
        try { return new JSONObject(value); } catch (JSONException e) { throw new IllegalArgumentException(e); }
    }
    static JSONObject j(Object... pairs) {
        JSONObject value = new JSONObject();
        try { for (int i=0;i<pairs.length;i+=2) value.put((String)pairs[i], pairs[i+1]); }
        catch (JSONException e) { throw new IllegalArgumentException(e); }
        return value;
    }
    static void put(JSONObject target, String key, Object value) {
        try { target.put(key,value); } catch(JSONException e) { throw new IllegalArgumentException(e); }
    }
    synchronized JSONObject read(String path, JSONObject fallback) throws IOException {
        File file = new File(root,path);
        return file.exists() ? obj(new String(Files.readAllBytes(file.toPath()),StandardCharsets.UTF_8)) : fallback;
    }
    synchronized void save(String path, JSONObject value) throws IOException {
        File target=new File(root,path);
        Files.createDirectories(target.getParentFile().toPath());
        Path temp=Files.createTempFile(target.getParentFile().toPath(), ".emma-", ".tmp");
        try {
            Files.write(temp,value.toString().getBytes(StandardCharsets.UTF_8));
            Files.move(temp,target.toPath(),StandardCopyOption.REPLACE_EXISTING,StandardCopyOption.ATOMIC_MOVE);
        } finally {Files.deleteIfExists(temp);}
    }
    private javax.crypto.SecretKey key() throws Exception {
        KeyStore ks = KeyStore.getInstance("AndroidKeyStore"); ks.load(null);
        if (!ks.containsAlias("emma-config")) {
            KeyGenerator generator = KeyGenerator.getInstance("AES", "AndroidKeyStore");
            generator.init(new KeyGenParameterSpec.Builder("emma-config",KeyProperties.PURPOSE_ENCRYPT|KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build());
            generator.generateKey();
        }
        return (javax.crypto.SecretKey)ks.getKey("emma-config",null);
    }
    synchronized void saveAgents(JSONArray agents) throws Exception {
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding"); cipher.init(Cipher.ENCRYPT_MODE,key());
        byte[] encrypted = cipher.doFinal(agents.toString().getBytes(StandardCharsets.UTF_8));
        save("agents.enc",j("iv",Base64.encodeToString(cipher.getIV(),Base64.NO_WRAP),"data",Base64.encodeToString(encrypted,Base64.NO_WRAP)));
    }
    synchronized JSONArray agents() throws Exception {
        JSONObject saved = read("agents.enc",new JSONObject());
        if (!saved.has("iv")) return new JSONArray();
        Cipher cipher=Cipher.getInstance("AES/GCM/NoPadding");
        cipher.init(Cipher.DECRYPT_MODE,key(),new GCMParameterSpec(128,Base64.decode(saved.getString("iv"),Base64.NO_WRAP)));
        return new JSONArray(new String(cipher.doFinal(Base64.decode(saved.getString("data"),Base64.NO_WRAP)),StandardCharsets.UTF_8));
    }
}
