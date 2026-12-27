package dev.lumna.emma;

import android.app.*;
import android.os.*;
import android.content.*;
import android.graphics.*;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.speech.RecognizerIntent;
import android.speech.tts.TextToSpeech;
import android.text.InputType;
import android.view.*;
import android.widget.*;
import org.json.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.zip.*;

/** Native Android UI; no WebView, no JS bridge, no remote executable code in the interface. */
public final class MainActivity extends Activity implements Engine.Listener {
    private static final int BG=0xff11121b,CARD=0xff1c1e2b,INK=0xfff2f0ff,MUTED=0xffa5a9bc,ACCENT=0xffb6a0ff;
    private Engine engine;
    private LinearLayout root,feed,toolbar;
    private ScrollView scroll;
    private EditText composer;
    private TextView status,attachment;
    private Button send;
    private String imageData;
    private AlertDialog pendingDialog;
    private Engine.Pending shownPending;
    private TextToSpeech tts;
    private boolean ttsReady;
    private io.noties.markwon.Markwon markdown;
    private int tab=0,mode=1;
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        markdown=io.noties.markwon.Markwon.builder(this).usePlugin(io.noties.markwon.ext.tables.TablePlugin.create(this)).build();
        try { engine=Engine.get(this); }
        catch(Exception e) { new AlertDialog.Builder(this).setMessage("Não foi possível abrir os dados locais: "+Engine.safeError(e)).setPositiveButton("Fechar",(d,w)->finish()).setCancelable(false).show();return; }
        tts=new TextToSpeech(this,result->{ ttsReady=result==TextToSpeech.SUCCESS; if(ttsReady) tts.setLanguage(new Locale("pt","BR")); });
        root=new LinearLayout(this);root.setOrientation(LinearLayout.VERTICAL);root.setBackgroundColor(BG);root.setPadding(dp(16),dp(12),dp(16),dp(8));
        root.setOnApplyWindowInsetsListener((v,insets)->{
            root.setPadding(dp(16)+insets.getSystemWindowInsetLeft(),dp(8)+insets.getSystemWindowInsetTop(),dp(16)+insets.getSystemWindowInsetRight(),dp(8)+insets.getSystemWindowInsetBottom());return insets;
        });
        setContentView(root); root.requestApplyInsets();
        LinearLayout title=row();
        TextView brand=text("Harness",30,INK); brand.setTypeface(null,Typeface.BOLD);
        title.addView(brand,new LinearLayout.LayoutParams(0,-2,1));
        title.addView(button("Agentes",this::agents)); title.addView(button("Projetos",this::projects));root.addView(title);
        status=text("",12,MUTED);root.addView(status);
        toolbar=row();
        toolbar.addView(button("Conversa",()->{tab=0;render();}),new LinearLayout.LayoutParams(0,-2,1));
        toolbar.addView(button("Arquivos",()->{tab=1;render();}),new LinearLayout.LayoutParams(0,-2,1));
        toolbar.addView(button("Status",this::showStatus),new LinearLayout.LayoutParams(0,-2,1));
        scroll=new ScrollView(this);scroll.setFillViewport(true);
        feed=column();scroll.addView(feed);root.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));
        root.addView(toolbar);
        LinearLayout modes=row();
        String[] labels={"Projetos","Chat","Código"};
        for(int i=0;i<labels.length;i++){
            final int choice=i;
            modes.addView(button(labels[i],()->{mode=choice;tab=0;render();}),new LinearLayout.LayoutParams(0,-2,1));
        }
        root.addView(modes);
        attachment=text("",12,ACCENT);attachment.setOnClickListener(v->{imageData=null;attachment.setText("");});root.addView(attachment);
        composer=edit("Converse, crie uma história ou construa um projeto…","");composer.setMinLines(2);composer.setMaxLines(6);root.addView(composer);
        if(state!=null) {composer.setText(state.getString("draft",""));mode=state.getInt("mode",1);}
        LinearLayout actions=row();
        actions.addView(button("Anexar",this::attach));
        actions.addView(button("Voz",()->{
            Intent intent=new Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH);intent.putExtra(RecognizerIntent.EXTRA_LANGUAGE,"pt-BR");intent.putExtra(RecognizerIntent.EXTRA_PROMPT,"Fale com Emma");
            try {startActivityForResult(intent,103);} catch(ActivityNotFoundException e) {toast("Nenhum reconhecedor de voz instalado");}
        }));
        actions.addView(button("Ler",this::speak));
        send=button("Enviar",()->{
            
            try {
                String input=composer.getText().toString();
                if((mode==2 || (mode==0 && engine.busy && engine.projectRun)) && imageData!=null) throw new IOException("Envie a imagem pelo Chat");
                if(mode==1) engine.chat(input,imageData);
                else if(mode==2) engine.enqueue(input);
                else if(mode==0 && engine.busy && engine.projectRun) engine.coordinate(input);
                else engine.send(input,imageData,mode==0);composer.setText("");imageData=null;attachment.setText("");tab=0;render();}
            catch(Exception e) {error(e);}
        });actions.addView(send,new LinearLayout.LayoutParams(0,-2,1));root.addView(actions);
        engine.listener=this;render();
    }
    @Override protected void onSaveInstanceState(Bundle state) { state.putInt("mode",mode); if(composer!=null) state.putString("draft",composer.getText().toString());super.onSaveInstanceState(state); }
    @Override protected void onDestroy() {
        if(engine!=null && engine.listener==this) engine.listener=null;
        if(pendingDialog!=null) pendingDialog.dismiss();
        for(android.webkit.WebView browser:previews.values()){if(browser.getParent() instanceof ViewGroup)((ViewGroup)browser.getParent()).removeView(browser);browser.destroy();}previews.clear();
        if(tts!=null) {tts.stop();tts.shutdown();}super.onDestroy();
    }
    @Override public void changed() {runOnUiThread(()->{if(!isFinishing() && !isDestroyed()) render();});}
    private void render() {
        JSONObject a=engine.agent(engine.activeAgent);
        status.setText(a.optString("name")+" · "+(a.optString("model").isEmpty()?"Configure um modelo":a.optString("model"))+" · "+(engine.busy?(engine.cancelled?"Cancelando…":"Em execução"):"Disponível"));
        send.setText(mode==2?"Enfileirar":"Enviar");
        composer.setHint(mode==2?"Adicionar pedido à fila…":mode==0 && engine.busy && engine.projectRun?"Converse com a coordenadora…":"Converse com a Emma…");
        composer.setEnabled(true);
        send.setEnabled(mode==1?!engine.replying:mode==2 || !engine.busy || (engine.projectRun && !engine.coordinating));
        status.setText((mode==0?"Projetos":mode==1?"Chat":"Código")+" · "+status.getText());
        visiblePreviews.clear();
        previewIndex=0;
        feed.removeAllViews();
        try {
            if(tab==0) {
                if(engine.busy) feed.addView(button("Parar tarefa",engine::cancel));
                if(mode==2){
                    JSONArray waiting=engine.queued();
                    for(int i=0;i<waiting.length();i++) feed.addView(text("Na fila · "+waiting.getJSONObject(i).getString("text"),14,MUTED));
                    if(!engine.busy && waiting.length()>0) feed.addView(button("Retomar fila",()->{try{engine.advance();}catch(Exception ex){error(ex);}}));
                }
                JSONArray transcript=mode==1?engine.chatHistory():engine.messages();
                if(transcript.length()==0) {
                    card("Um espaço para criar", "Conversa, código, histórias e ações no mesmo chat.\n\n1. Configure endereço e modelo em Agentes.\n2. Escolha o nível de permissão.\n3. Diga o que quer construir.\n\nOllama/servidores compatíveis usam a URL terminada em /v1. Modelo local nesta versão significa servidor na rede, não inferência dentro do celular.",false);
                }
                for(int i=0;i<transcript.length();i++) {
                    JSONObject m=transcript.getJSONObject(i);String role=m.optString("role");
                    if(role.equals("tool")) continue;
                    String content=visible(m.opt("content"));
                    if(content.trim().isEmpty()) continue;
                    messageCard(role.equals("user")?"Você":a.optString("name","Emma"),content,role.equals("user"));

                }
                if(mode==0){JSONArray discussion=engine.discussion(); for(int i=0;i<discussion.length();i++){JSONObject entry=discussion.getJSONObject(i);boolean user="user".equals(entry.optString("role"));messageCard(user?"Você · coordenação":"Emma · coordenadora",entry.optString("content"),user);} }
                if(engine.replying || engine.coordinating || engine.busy){
                    LinearLayout progress=row();progress.addView(new ProgressBar(this),dp(22),dp(22));
                    progress.addView(text(engine.replying || engine.coordinating?"  Emma está respondendo…":engine.pending!=null?"  Aguardando sua decisão":"  Executora trabalhando…",14,ACCENT));feed.addView(progress);
                }
                if(!engine.busy) {
                    JSONArray log=engine.events();
                    for(int i=log.length()-1;i>=0;i--) {
                        String event=log.getJSONObject(i).optString("text");
                        if(event.startsWith("Execução iniciada")) break;
                        if(event.startsWith("Falha:") || event.startsWith("Limite de 18")) {card("Execução",event,false);break;}
                    }
                }
            } else if(tab==1) {
                TextView heading=text("Arquivos deste projeto",21,INK);feed.addView(heading);
                feed.addView(text("Armazenamento privado · projeto "+engine.project.substring(0,8),12,MUTED));
                LinearLayout tools=row();tools.addView(button("Importar texto",()->pick("text/*",102)));tools.addView(button("Novo arquivo",this::newFile));tools.addView(button("Exportar ZIP",this::exportProject));feed.addView(tools);
                for(String path:engine.workspace.files()) feed.addView(button(path,()->openFile(path)));
            } else {
                feed.addView(text("Registro de ações e resultados",21,INK));
                feed.addView(text("Mostra ferramentas, falhas e resultados observáveis. O encerramento de um loop não confirma que o trabalho está correto.",13,MUTED));
                JSONArray events=engine.events();
                for(int i=0;i<events.length();i++) card("Evento "+(i+1),events.getJSONObject(i).optString("text"),false);
            }
            if(tab!=1) scroll.post(()->scroll.fullScroll(View.FOCUS_DOWN));
            Iterator<Map.Entry<String,android.webkit.WebView>> iterator=previews.entrySet().iterator();
            while(iterator.hasNext()){
                Map.Entry<String,android.webkit.WebView> entry=iterator.next();
                if(!visiblePreviews.contains(entry.getKey())){
                    android.webkit.WebView old=entry.getValue();
                    if(old.getParent() instanceof ViewGroup)((ViewGroup)old.getParent()).removeView(old);
                    old.destroy();iterator.remove();
                }
            }
            if(mode==1 && engine.pending!=null && tab==0){
                Engine.Pending waiting=engine.pending;
                feed.addView(button(waiting.title,()->{if(engine.pending==waiting){shownPending=null;showPending();}}));
            } else showPending();
        } catch(Exception e) {feed.addView(text("Falha ao mostrar os dados: "+Engine.safeError(e),14,INK));}
    }
    static String visible(Object content) {
        if(content==null || content==JSONObject.NULL) return "";
        if(content instanceof JSONArray) {
            StringBuilder result=new StringBuilder();JSONArray parts=(JSONArray)content;
            for(int i=0;i<parts.length();i++) {JSONObject part=parts.optJSONObject(i);if(part!=null) result.append(part.optString("type").equals("image_url")?"\n[Imagem anexada]":part.optString("text"));}
            return result.toString();
        }
        return content.toString();
    }
    private void showPending() {
        Engine.Pending p=engine.pending;
        if(p==shownPending) return;
        if(pendingDialog!=null) pendingDialog.dismiss();
        shownPending=p;
        if(p==null) return;
        LinearLayout body=column();TextView detail=text(p.detail,15,INK);detail.setTextIsSelectable(true);body.addView(detail);
        EditText answer=edit("Sua resposta","");if(p.question) body.addView(answer);
        AlertDialog.Builder builder=new AlertDialog.Builder(this).setTitle(p.title).setView(scrolled(body)).setNegativeButton(p.question?"Não responder":"Negar",(d,w)->p.result.complete(null));
        builder.setPositiveButton(p.question?"Responder":"Permitir uma vez",null);
        pendingDialog=builder.create();pendingDialog.setOnCancelListener(d->p.result.complete(null));pendingDialog.show();
        pendingDialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v->{
            if(p.question && answer.getText().toString().trim().isEmpty()) {answer.setError("Escreva uma resposta");return;}
            p.result.complete(p.question?answer.getText().toString():"allow");pendingDialog.dismiss();
        });
    }
    private void showStatus() {
        LinearLayout body=column();
        JSONArray log=engine.events();
        body.addView(text(engine.busy?"Tarefa em andamento":"Nenhuma tarefa em andamento",18,INK));
        for(int i=log.length()-1;i>=Math.max(0,log.length()-30);i--)
            body.addView(text(log.optJSONObject(i).optString("text"),14,MUTED));
        new AlertDialog.Builder(this).setTitle("Status do projeto").setView(scrolled(body))
            .setPositiveButton("Voltar à conversa",null).show();
    }
    private final Map<String,android.webkit.WebView> previews=new HashMap<>();
    private final Set<String> visiblePreviews=new HashSet<>();
    private int previewIndex;
    private android.webkit.WebView preview(String html) {
        String key=engine.project+"/"+mode+"/"+(previewIndex++)+"/"+html;
        visiblePreviews.add(key);
        android.webkit.WebView existing=previews.get(key);
        if(existing!=null) {
            if(existing.getParent() instanceof ViewGroup) ((ViewGroup)existing.getParent()).removeView(existing);
            return existing;
        }
        android.webkit.WebView browser=new android.webkit.WebView(this);
        browser.getSettings().setAllowFileAccess(false);
        browser.getSettings().setAllowContentAccess(false);
        browser.getSettings().setBlockNetworkLoads(true);
        browser.getSettings().setJavaScriptEnabled(true);
        browser.setWebViewClient(new android.webkit.WebViewClient(){
            @Override public boolean shouldOverrideUrlLoading(android.webkit.WebView view,android.webkit.WebResourceRequest request){return true;}
        });
        previews.put(key,browser);
        browser.loadData(android.util.Base64.encodeToString(html.getBytes(StandardCharsets.UTF_8),android.util.Base64.NO_WRAP),"text/html","base64");
        return browser;
    }
    private void agents() {
        if(engine.busy) {toast("Aguarde a execução para alterar agentes");return;}
        try {
            String[] labels=new String[engine.agents.length()+1];
            for(int i=0;i<engine.agents.length();i++) labels[i]=engine.agents.getJSONObject(i).optString("name")+(engine.agents.getJSONObject(i).optString("id").equals(engine.activeAgent)?" ✓":"");
            labels[labels.length-1]="+ Criar agente";
            new AlertDialog.Builder(this).setTitle("Seus agentes").setItems(labels,(d,index)->{
                if(index==engine.agents.length()) editAgent(Store.j("id",UUID.randomUUID().toString(),"name","Novo agente","level",0));
                else {JSONObject selected=engine.agents.optJSONObject(index);new AlertDialog.Builder(this).setTitle(selected.optString("name")).setItems(new String[]{"Conversar com este agente","Editar configuração"},(d2,option)->{
                    if(option==1) editAgent(selected); else try {engine.selectAgent(selected.getString("id"));} catch(Exception e){error(e);}
                }).show();}
            }).show();
        } catch(Exception e) {error(e);}
    }
    private void editAgent(JSONObject original) {
        LinearLayout body=column();
        EditText name=field(body,"Nome",original.optString("name"));
        EditText prompt=field(body,"Personalidade e system prompt",original.optString("prompt"));prompt.setMinLines(4);
        EditText url=field(body,"URL compatível com OpenAI · ex.: http://192.168.1.10:11434/v1",original.optString("url"));url.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_URI);
        EditText model=field(body,"Nome exato do modelo",original.optString("model"));
        EditText key=field(body,"Chave da API (opcional)",original.optString("key"));key.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_PASSWORD);
        body.addView(text("Permissões máximas deste agente",14,INK));
        Spinner permission=new Spinner(this);String[] levels={"0 · Consulta de arquivos","1 · Salvar no projeto; MCP pede permissão","2 · Acima + terminal com aprovação"};permission.setAdapter(new ArrayAdapter<>(this,android.R.layout.simple_spinner_dropdown_item,levels));permission.setSelection(original.optInt("level",0));body.addView(permission);
        CheckBox confirmWrites=new CheckBox(this);confirmWrites.setText("Pedir confirmação antes de salvar cada arquivo");confirmWrites.setTextColor(INK);confirmWrites.setChecked(original.optBoolean("confirmWrites",false));body.addView(confirmWrites);
        body.addView(text("Nos níveis 1 e 2, arquivos do projeto são salvos sem perguntas por padrão. Marque a opção acima para confirmar cada escrita. Conversas e histórias podem ser respondidas direto no chat.",12,MUTED));
        EditText mcp=field(body,"MCP HTTP · protocolo 2025-11-25 (opcional)",original.optString("mcp"));
        EditText mcpKey=field(body,"Token Bearer MCP (opcional)",original.optString("mcpKey"));mcpKey.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_PASSWORD);
        body.addView(text("A conversa e os trechos recuperados são enviados ao servidor configurado. HTTP é permitido apenas para IPs privados/localhost. A chave fica cifrada pelo Android Keystore. Inferência embarcada, imagem/vídeo gerados e áudio generativo ainda estão pendentes.",12,MUTED));
        AlertDialog dialog=new AlertDialog.Builder(this).setTitle("Configurar agente").setView(scrolled(body)).setNegativeButton("Cancelar",null).setPositiveButton("Salvar",null).create();dialog.show();
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v->{
            try {
                if(name.getText().toString().trim().isEmpty()) throw new IOException("Informe o nome do agente");
                if(!url.getText().toString().trim().isEmpty()) Network.endpoint(url.getText().toString().trim(),"");
                if(!mcp.getText().toString().trim().isEmpty()) Network.endpoint(mcp.getText().toString().trim(),"");
                engine.saveAgent(Store.j("id",original.optString("id"),"name",name.getText().toString().trim(),"prompt",prompt.getText().toString(),"url",url.getText().toString().trim(),"model",model.getText().toString().trim(),"key",key.getText().toString().trim(),"level",permission.getSelectedItemPosition(),"confirmWrites",confirmWrites.isChecked(),"mcp",mcp.getText().toString().trim(),"mcpKey",mcpKey.getText().toString().trim()));dialog.dismiss();
            } catch(Exception e) {error(e);}
        });
    }
    private void projects() {
        if(engine.busy) {toast("Aguarde a execução para trocar de projeto");return;}
        File[] entries=new File(engine.store.root,"projects").listFiles(File::isDirectory);
        List<String> ids=new ArrayList<>();if(entries!=null) {Arrays.sort(entries,Comparator.comparing(File::getName));for(File f:entries) ids.add(f.getName());}
        List<String> labels=new ArrayList<>();labels.add("+ Novo projeto / conversa");
        for(String id:ids) labels.add("Projeto "+id.substring(0,Math.min(8,id.length()))+(engine.project.equals(id)?" ✓":""));
        new AlertDialog.Builder(this).setTitle("Projetos locais").setItems(labels.toArray(new String[0]),(d,index)->{
            try {engine.loadProject(index==0?UUID.randomUUID().toString():ids.get(index-1));imageData=null;attachment.setText("");composer.setText("");render();}catch(Exception e){error(e);}
        }).show();
    }
    private void newFile() {
        if(engine.busy) {toast("Aguarde a execução");return;}
        EditText path=edit("Ex.: src/main.py","");
        new AlertDialog.Builder(this).setTitle("Criar arquivo").setView(path).setNegativeButton("Cancelar",null).setPositiveButton("Criar",(d,w)->{
            try {String p=path.getText().toString();if(engine.workspace.resolve(p).exists()) throw new IOException("O arquivo já existe");engine.workspace.write(p,"");openFile(p);}catch(Exception e){error(e);}
        }).show();
    }
    private void openFile(String path) {
        try {
            String original=engine.workspace.read(path);
            EditText content=edit("Conteúdo",original);content.setTypeface(Typeface.MONOSPACE);content.setMinLines(12);content.setTextSize(13);content.setEnabled(!engine.busy);
            AlertDialog dialog=new AlertDialog.Builder(this).setTitle(path).setView(scrolled(content)).setNegativeButton("Fechar",null).setPositiveButton("Salvar",null).create();dialog.show();
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).setEnabled(!engine.busy);
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v->{try{
                if(engine.busy) throw new IOException("Aguarde a execução");
                if(!engine.workspace.read(path).equals(original)) throw new IOException("Arquivo mudou; abra novamente para editar");
                engine.workspace.write(path,content.getText().toString());engine.event("Arquivo editado pelo usuário: "+path);dialog.dismiss();render();
            }catch(Exception e){error(e);}});
        } catch(Exception e) {error(e);}
    }
    private void attach() {
        if(engine.busy) {toast("Aguarde a execução");return;}
        new AlertDialog.Builder(this).setTitle("Adicionar ao projeto").setItems(new String[]{"Imagem para visão (modelo deve suportar)","Documento de texto para consulta local"},(d,w)->pick(w==0?"image/*":"text/*",w==0?101:102)).show();
    }
    private void pick(String mime,int code) {Intent i=new Intent(Intent.ACTION_OPEN_DOCUMENT).setType(mime).addCategory(Intent.CATEGORY_OPENABLE);try{startActivityForResult(i,code);}catch(ActivityNotFoundException e){toast("Seletor de arquivos indisponível");}}
    private void exportProject() {
        if(engine.busy) {toast("Aguarde a execução antes de exportar");return;}
        Intent intent=new Intent(Intent.ACTION_CREATE_DOCUMENT).setType("application/zip").addCategory(Intent.CATEGORY_OPENABLE).putExtra(Intent.EXTRA_TITLE,"Emma-"+engine.project.substring(0,8)+".zip");
        try{startActivityForResult(intent,104);}catch(ActivityNotFoundException e){toast("Seletor de arquivos indisponível");}
    }
    @Override protected void onActivityResult(int request,int result,Intent data) {
        super.onActivityResult(request,result,data);if(result!=RESULT_OK || data==null) return;
        try {
            if(request==103) {ArrayList<String> words=data.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS);if(words!=null && !words.isEmpty()) composer.append(words.get(0));return;}
            Uri uri=data.getData();if(uri==null) return;
            if(engine.busy) throw new IOException("Aguarde a execução antes de importar/exportar");
            if(request==104) {
                try(OutputStream stream=getContentResolver().openOutputStream(uri);ZipOutputStream zip=new ZipOutputStream(Objects.requireNonNull(stream))) {
                    for(String path:engine.workspace.files()) {zip.putNextEntry(new ZipEntry(path));java.nio.file.Files.copy(engine.workspace.resolve(path).toPath(),zip);zip.closeEntry();}
                    zip.putNextEntry(new ZipEntry("_conversa.json"));zip.write(engine.messages().toString(2).getBytes(StandardCharsets.UTF_8));zip.closeEntry();
                    zip.putNextEntry(new ZipEntry("_chat.json"));zip.write(engine.chatHistory().toString(2).getBytes(StandardCharsets.UTF_8));zip.closeEntry();
                    zip.putNextEntry(new ZipEntry("_execucao.json"));zip.write(engine.events().toString(2).getBytes(StandardCharsets.UTF_8));zip.closeEntry();
                }
                toast("Projeto exportado com conversa e registro de execução");return;
            }
            byte[] bytes;
            try(InputStream input=getContentResolver().openInputStream(uri);ByteArrayOutputStream output=new ByteArrayOutputStream()) {
                if(input==null) throw new IOException("Não foi possível abrir o arquivo");byte[] buffer=new byte[8192];int count;
                while((count=input.read(buffer))!=-1) {if(output.size()+count>(request==101?8_000_000:512_000)) throw new IOException("Arquivo excede o limite de importação");output.write(buffer,0,count);}bytes=output.toByteArray();
            }
            if(request==101) {
                BitmapFactory.Options bounds=new BitmapFactory.Options();bounds.inJustDecodeBounds=true;BitmapFactory.decodeByteArray(bytes,0,bytes.length,bounds);
                if(bounds.outWidth<1 || bounds.outHeight<1) throw new IOException("Formato de imagem não suportado");
                BitmapFactory.Options options=new BitmapFactory.Options();options.inSampleSize=1;while(bounds.outWidth/options.inSampleSize>1280 || bounds.outHeight/options.inSampleSize>1280) options.inSampleSize*=2;
                Bitmap bitmap=BitmapFactory.decodeByteArray(bytes,0,bytes.length,options);if(bitmap==null) throw new IOException("Não foi possível decodificar a imagem");
                ByteArrayOutputStream image=new ByteArrayOutputStream();bitmap.compress(Bitmap.CompressFormat.JPEG,80,image);bitmap.recycle();
                imageData="data:image/jpeg;base64,"+android.util.Base64.encodeToString(image.toByteArray(),android.util.Base64.NO_WRAP);attachment.setText("Imagem pronta para enviar · toque para remover");
            } else {
                String text=new String(bytes,StandardCharsets.UTF_8);if(text.indexOf('\0')>=0) throw new IOException("Importe um arquivo de texto UTF-8");
                String path="referencias/"+UUID.randomUUID().toString().substring(0,8)+".txt";engine.workspace.write(path,text);engine.event("Documento importado: "+path);tab=1;render();
            }
        } catch(Exception e) {error(e);}
    }
    private void speak() {
        if(!ttsReady) {toast("Síntese de voz indisponível no aparelho");return;}
        JSONArray messages=mode==1?engine.chatHistory():engine.messages();for(int i=messages.length()-1;i>=0;i--){JSONObject m=messages.optJSONObject(i);if(m!=null && "assistant".equals(m.optString("role"))){String value=visible(m.opt("content"));if(value.isEmpty()) continue;tts.speak(Engine.limit(value,TextToSpeech.getMaxSpeechInputLength()-30),TextToSpeech.QUEUE_FLUSH,null,"emma");return;}}
        toast("Nenhuma resposta para ler");
    }
    private void messageCard(String title,String source,boolean user) {
        LinearLayout box=column();
        box.setPadding(dp(14),dp(9),dp(14),dp(12));
        if(user) box.setBackground(shape(0xff302944));
        box.addView(text(title,12,user?MUTED:ACCENT));
        org.commonmark.node.Node document=markdown.parse(source);
        org.commonmark.node.Document prose=new org.commonmark.node.Document();
        for(org.commonmark.node.Node node=document.getFirstChild();node!=null;) {
            org.commonmark.node.Node next=node.getNext();
            if(node instanceof org.commonmark.node.FencedCodeBlock || node instanceof org.commonmark.node.IndentedCodeBlock) {
                addProse(box,prose);
                prose=new org.commonmark.node.Document();
                String language="",code;
                if(node instanceof org.commonmark.node.FencedCodeBlock) {
                    org.commonmark.node.FencedCodeBlock fence=(org.commonmark.node.FencedCodeBlock)node;
                    language=fence.getInfo().trim().split("\\s+",2)[0];
                    code=fence.getLiteral();
                } else code=((org.commonmark.node.IndentedCodeBlock)node).getLiteral();
                addCode(box,language,code,!user);
            } else prose.appendChild(node);
            node=next;
        }
        addProse(box,prose);
        LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(-1,-2);
        params.topMargin=dp(8);
        if(user) params.leftMargin=dp(32);
        feed.addView(box,params);
    }
    private void addProse(LinearLayout box,org.commonmark.node.Document prose) {
        if(prose.getFirstChild()==null) return;
        TextView value=text("",16,INK);
        value.setTextIsSelectable(true);
        value.setLineSpacing(dp(3),1);
        markdown.setParsedMarkdown(value,markdown.render(prose));
        box.addView(value);
    }
    private HorizontalScrollView codeView(String source,int lines) {
        TextView value=text(source,14,INK);
        value.setTypeface(Typeface.MONOSPACE);
        value.setTextIsSelectable(true);
        value.setMaxLines(lines);
        value.setPadding(dp(10),dp(6),dp(10),dp(8));
        HorizontalScrollView horizontal=new HorizontalScrollView(this);
        horizontal.addView(value);
        return horizontal;
    }
    private void addCode(LinearLayout box,String language,String code,boolean assistant) {
        LinearLayout panel=column();
        panel.setBackground(shape(CARD));
        LinearLayout header=row();
        header.addView(text(language.isEmpty()?"Código":language,13,ACCENT),new LinearLayout.LayoutParams(0,-2,1));
        header.addView(button("Copiar",()->{
            android.content.ClipboardManager clipboard=(android.content.ClipboardManager)getSystemService(CLIPBOARD_SERVICE);
            clipboard.setPrimaryClip(ClipData.newPlainText("Código",code));
            toast("Código copiado");
        }));
        panel.addView(header);
        if(assistant && "html".equalsIgnoreCase(language)) panel.addView(preview(code),new LinearLayout.LayoutParams(-1,dp(320)));
        panel.addView(codeView(code,10));
        if(code.split("\\n",-1).length>10) panel.addView(button("Ver código completo",()->{
            new AlertDialog.Builder(this).setTitle(language.isEmpty()?"Código":language)
                .setView(scrolled(codeView(code,Integer.MAX_VALUE))).setPositiveButton("Fechar",null).show();
        }));
        box.addView(panel);
    }
    private void card(String title,String content,boolean user) {
        LinearLayout box=column();box.setBackground(shape(user?0xff302944:CARD));box.setPadding(dp(16),dp(12),dp(16),dp(14));
        TextView label=text(title,12,ACCENT);box.addView(label);TextView value=text(content,16,INK);value.setTextIsSelectable(true);value.setLineSpacing(dp(3),1);box.addView(value);
        LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(-1,-2);params.topMargin=dp(8);params.bottomMargin=dp(4);feed.addView(box,params);
    }
    private LinearLayout column() {LinearLayout l=new LinearLayout(this);l.setOrientation(LinearLayout.VERTICAL);l.setPadding(dp(4),dp(4),dp(4),dp(4));return l;}
    private LinearLayout row() {LinearLayout l=new LinearLayout(this);l.setGravity(Gravity.CENTER_VERTICAL);return l;}
    private TextView text(String value,int size,int color) {TextView t=new TextView(this);t.setText(value);t.setTextSize(size);t.setTextColor(color);t.setPadding(0,dp(4),0,dp(4));return t;}
    private Button button(String label,Runnable action) {Button b=new Button(this);b.setText(label);b.setTextSize(12);b.setTextColor(INK);b.setAllCaps(false);b.setMinWidth(0);b.setMinimumWidth(0);b.setPadding(dp(10),dp(3),dp(10),dp(3));b.setOnClickListener(v->action.run());return b;}
    private EditText edit(String hint,String value) {EditText e=new EditText(this);e.setHint(hint);e.setText(value);e.setTextSize(15);e.setTextColor(INK);e.setHintTextColor(MUTED);e.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_MULTI_LINE|InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);e.setPadding(dp(12),dp(10),dp(12),dp(10));e.setBackground(shape(CARD));return e;}
    private EditText field(LinearLayout body,String label,String value) {body.addView(text(label,12,MUTED));EditText e=edit(label,value);body.addView(e,new LinearLayout.LayoutParams(-1,-2));return e;}
    private ScrollView scrolled(View body) {ScrollView s=new ScrollView(this);s.setPadding(dp(16),dp(8),dp(16),dp(8));s.addView(body);return s;}
    private GradientDrawable shape(int color) {GradientDrawable d=new GradientDrawable();d.setColor(color);d.setCornerRadius(dp(18));return d;}
    private int dp(int value) {return Math.round(value*getResources().getDisplayMetrics().density);}
    private void toast(String value) {Toast.makeText(this,value,Toast.LENGTH_LONG).show();}
    private void error(Exception e) {new AlertDialog.Builder(this).setTitle("Emma").setMessage(Engine.safeError(e)).setPositiveButton("Entendi",null).show();}
}
