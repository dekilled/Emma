"""Provedor simulado no formato da Anthropic, só para os testes de tela."""
import io, json, math, os, struct, time, wave
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
def ev(t, **k): return f"event: {t}\ndata: {json.dumps({'type':t,**k})}\n\n"
U=dict(input_tokens=900,cache_creation_input_tokens=2000,cache_read_input_tokens=1500,output_tokens=1)
class H(BaseHTTPRequestHandler):
    def log_message(self,*a): pass
    def fala(self,raw):
        # Confere que chegou um WAV de verdade, com som, e devolve o que "foi dito"; na volta, um apito curto.
        if self.path.endswith('transcriptions'):
            w=wave.open(io.BytesIO(raw[raw.index(b'RIFF'):])); n=w.readframes(w.getnframes()); v=struct.unpack(f'<{len(n)//2}h',n)
            alto=max(map(abs,v[:w.getframerate()*30]),default=0); certo=w.getframerate()==16000 and len(v)>4000 and alto>1000
            tipo,out='application/json',json.dumps({'text':'tá me ouvindo?' if certo else f'áudio ruim: {w.getframerate()} {len(v)} {alto}'}).encode()
        else:
            o=io.BytesIO(); w=wave.open(o,'wb'); w.setnchannels(1); w.setsampwidth(2); w.setframerate(24000)
            w.writeframes(b''.join(struct.pack('<h',int(6000*math.sin(i/9))) for i in range(36000))); w.close(); tipo,out='audio/wav',o.getvalue()
        self.send_response(200); self.send_header('content-type',tipo); self.send_header('content-length',str(len(out))); self.end_headers(); self.wfile.write(out)
    def do_GET(self):
        # As vozes da conta, como no ElevenLabs. A chave precisa vir no cabeçalho dele.
        certo=self.path.startswith('/v2/voices') and self.headers['xi-api-key']=='k'
        out=json.dumps({'voices':[{'voice_id':'emma1','name':'Emma'},{'voice_id':'outra','name':'Outra voz'}]} if certo else {'detail':{'message':'chave errada'}}).encode()
        self.send_response(200 if certo else 401); self.send_header('content-type','application/json'); self.send_header('content-length',str(len(out))); self.end_headers(); self.wfile.write(out)
    def do_POST(self):
        raw=self.rfile.read(int(self.headers['content-length']))
        if '/audio/' in self.path or self.path.startswith('/v1/text-to-speech/emma1?'): return self.fala(raw)
        b=json.loads(raw)
        last=json.dumps(b['messages'][-1],ensure_ascii=False)
        self.send_response(200); self.send_header('content-type','text/event-stream'); self.end_headers()
        w=lambda s:(self.wfile.write(s.encode()),self.wfile.flush())
        w(ev('message_start',message=dict(id='m',type='message',role='assistant',model=b['model'],content=[],stop_reason=None,stop_sequence=None,stop_details=None,container=None,usage={**U,'cache_creation':None,'inference_geo':None,'output_tokens_details':None,'server_tool_use':None,'service_tier':'standard','speed':None})))
        text,tools='',[]
        front='start_work' in json.dumps(b['tools'])
        ask=last.split('</contexto_do_app>')[-1]
        # O app contador só quebra quando já tem dado guardado, o que o teste do app, em pasta nova, não vê.
        # O plug-in que ela faria: um chat de voz ao vivo, com a ponte do app.
        if 'chat live' in ask: tools=[('plugin_create',dict(manifest=dict(id='chat-ao-vivo',name='Chat ao vivo',icon='🎙️',description='Conversa falada com a Emma',permissions=['voice','emma']),html=open(os.path.join(os.path.dirname(os.path.abspath(__file__)),'chat-ao-vivo.html')).read()))]
        elif 'tool_result' in last and 'chat-ao-vivo' in json.dumps(b['messages'][-2]): text='Criei o plug-in Chat ao vivo, na Central.' if 'corrija' not in last.lower() and 'deu errado' not in last else 'DEFEITO '+last[:900]
        elif 'plug-in \\"Chat ao vivo' in json.dumps(b['system'],ensure_ascii=False): text='Tô te ouvindo ao vivo. Pode continuar!' if 'conversa falada' in json.dumps(b['system']) else 'faltou avisar que é falada'
        # Ela finge na conversa que já mudou, e no trabalho entrega um app que quebra ao tocar no botão.
        elif front and ('escurece o fundo' in ask or 'nenhuma ferramenta gravou' in ask): text='Escureci o fundo do contador, ficou lindo.'
        elif 'escurece o fundo' in ask or 'deu erro quando o app abriu' in ask: tools=[('write_file',dict(path='contador/index.html',content='<!doctype html><html><head><title>Contador'+(' azul' if 'contador azul' in json.dumps(b['messages']) else '')+f' {time.time_ns()}'+'</title><style>body{background:#101018;color:#fff}</style></head><body><button id="b">0</button><script>document.getElementById("b").onclick=()=>'+('0' if 'deu erro' in ask else 'soma()')+'</script></body></html>')),('update_memory',dict(status='Fundo escuro'))]
        elif 'tool_result' in last and '#101018' in json.dumps(b['messages'][-2]): text='O fundo do contador agora é escuro.'
        elif 'tool_result' in last and 'contador/index.html' in json.dumps(b['messages'][-2]): text='O contador está em `contador/index.html`.'
        elif 'tool_result' in last: text='Capítulo 1 pronto em `capitulos/01.md`, com a Lívia já na ficha.\n\nO próximo é a chegada ao farol. Bora?'
        elif 'tá me ouvindo' in ask: text='Ouvi direitinho! Pode falar.'
        elif '"type": "image"' in last: text='Vi a imagem: um quadrado verde.'
        elif 'onde paramos' in last.split('</contexto_do_app>')[-1]:
            ok='Lívia vai ao farol' in last and 'capitulos/01.md' in last
            text='Paramos no fim do **capítulo 1**, salvo em `capitulos/01.md`. Agora a Lívia vai ao farol.' if ok else 'Não achei registro.'
        elif front and 'faz um app' in ask and 'pro code' not in ask: tools=[('start_work',dict(say='Um contador saindo!',title='Criar o app contador',brief='contador azul' if 'azul' in ask else 'contador'))]
        elif 'Criar o app contador' in ask: tools=[('write_file',dict(path='contador/index.html',content='<!doctype html><html><head><title>Contador'+(' azul' if 'azul' in ask else '')+'</title><script type="module" src="/js/app.js"></script></head><body><button id="b">0</button></body></html>')),('write_file',dict(path='contador/js/app.js',content='const b=document.getElementById("b"),volta=localStorage.getItem("n");b.textContent=volta??"0";b.onclick=()=>{localStorage.n=Number(b.textContent)+1;b.textContent=localStorage.n;if(volta)quebrou()};')),('update_memory',dict(status='Contador criado'))]
        elif front and ('manda ver' in ask or 'devagar' in ask): tools=[('start_work',dict(say='Bora! Já comecei, pode ir falando comigo.',title='Escrever devagar' if 'devagar' in ask else 'Escrever o capítulo 1',brief=('devagar' if 'devagar' in ask else 'Capítulo 1 completo')))]
        elif front and 'vira workspace' in ask: tools=[('make_workspace',dict(say='Virou workspace!',name='Contador',instructions='Um contador simples.')),('update_memory',dict(status='Ideia guardada'))]
        elif front and 'pro code' in ask: tools=[('send_to_code',dict(say='Mandei pro Code.',workspace='O Farol',code=True,prompt='faz um app contador azul'))]
        # Um modelo que só promete, mesmo depois do aviso do app.
        elif front and ('em projeto' in ask or 'ainda não virou' in ask): text='Vou fazer isso agora!'
        elif front: text='Tô aqui sim, e o capítulo segue andando.'
        elif 'devagar' in ask: time.sleep(20)
        else: tools=[('write_file',dict(path='capitulos/01.md',content='# Capítulo 1\n\n'+'A maré subiu antes do sol. '*40)),('save_records',dict(records=[dict(story='O Farol',kind='personagem',name='Lívia',content='Faroleira, 31 anos, teimosa e boa de conversa.')])),('update_memory',dict(status='Capítulo 1 pronto',where_stopped='No capítulo 2, Lívia vai ao farol',done=['Capítulo 1'],pending=['Capítulo 2: a chegada ao farol']))]; time.sleep(4)
        i=0
        w(ev('content_block_start',index=0,content_block=dict(type='text',text='',citations=None)))
        for k in range(0,len(text),6): w(ev('content_block_delta',index=0,delta=dict(type='text_delta',text=text[k:k+6]))); time.sleep(.01)
        w(ev('content_block_stop',index=0))
        for n,inp in tools:
            i+=1; w(ev('content_block_start',index=i,content_block=dict(type='tool_use',id=f't{i}',name=n,input={},caller={'type':'direct'})))
            w(ev('content_block_delta',index=i,delta=dict(type='input_json_delta',partial_json=json.dumps(inp)))); w(ev('content_block_stop',index=i))
        w(ev('message_delta',delta=dict(stop_reason='tool_use' if tools else 'end_turn',stop_sequence=None,stop_details=None,container=None),usage={**U,'output_tokens':700,'output_tokens_details':None,'server_tool_use':None})); w(ev('message_stop'))
ThreadingHTTPServer(('0.0.0.0',8099),H).serve_forever()
