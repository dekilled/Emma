"""Passos do teste de tela no Linux, por WebDriver. Chamado por linux.sh."""
import base64, json, os, sys, time, urllib.error, urllib.request
D='http://127.0.0.1:4444'
def rq(m,p,b=None):
    r=urllib.request.Request(D+p,method=m,data=None if b is None else json.dumps(b).encode(),headers={'content-type':'application/json'})
    try: return json.load(urllib.request.urlopen(r,timeout=60))['value']
    except urllib.error.HTTPError as e: raise SystemExit(f'{p} {e.read().decode()[:500]}')
s=rq('POST','/session',{'capabilities':{'alwaysMatch':{'tauri:options':{'application':os.environ['LUMNA_BIN']}}}})['sessionId']
S='/session/'+s
js=lambda c,*a: rq('POST',S+'/execute/sync',{'script':c,'args':list(a)})
def wait(c,t=25):
    e=time.time()+t
    while time.time()<e:
        v=js('return '+c)
        if v: return v
        time.sleep(.2)
    shot('falha'); raise SystemExit('esperando: '+c+'\n'+js('return document.body.innerText'))
def shot(n): open(f"{os.environ['SHOTS']}/{n}.png",'wb').write(base64.b64decode(rq('GET',S+'/screenshot')))
def el(css): return list(rq('POST',S+'/element',{'using':'css selector','value':css}).values())[0]
def xp(x): return list(rq('POST',S+'/element',{'using':'xpath','value':x}).values())[0]
def click(e): rq('POST',S+f'/element/{e}/click',{})
def typ(e,t): rq('POST',S+f'/element/{e}/value',{'text':t})
def clear(e): rq('POST',S+f'/element/{e}/clear',{})
btn=lambda t: click(xp(f'//button[normalize-space(.)="{t}"]'))
def actions(*a): rq('POST',S+'/actions',{'actions':[{'type':'pointer','id':'m','parameters':{'pointerType':'mouse'},'actions':list(a)}]})
def arrasta(i,n=None):
    # Segura os pontinhos juntos, leva até o lugar da área (0, 1 ou 2) e solta.
    x,y,w=js('const r=[...document.querySelectorAll(".dots")].find(d=>d.offsetWidth).getBoundingClientRect();return [r.x,r.y+15,r.width]'); mv=lambda X,d=80: dict(type='pointerMove',duration=d,x=int(X),y=int(y))
    actions(mv(x+w/2,0),dict(type='pointerDown',button=0),mv(x+w/2+20),mv(x+w*(i+1)/4),dict(type='pause',duration=300))
    wait(f'[...document.querySelectorAll(".dots")].some(d=>d.offsetWidth&&d.children[{i}].dataset.over=="true")')
    if n: shot(n)
    actions(dict(type='pointerUp',button=0)); wait('[...document.querySelectorAll(".dots")].every(d=>d.dataset.open=="false")',4)
    time.sleep(.5); juntos()
def juntos():
    # Fechados, os três ficam no meio da tela e com o mesmo espaço entre eles.
    m,r=js('const s=[...document.querySelectorAll(".dots")].find(d=>d.offsetWidth),b=s.getBoundingClientRect();return [b.x+b.width/2,[...s.querySelectorAll(".dot")].map(d=>{const q=d.getBoundingClientRect();return [q.left,q.right]})]')
    a,b=r[1][0]-r[0][1],r[2][0]-r[1][1]
    assert abs(a-b)<1 and abs((r[0][0]+r[2][1])/2-m)<1, f'pontinhos tortos: {a} {b} {r} {m}'
end=lambda: rq('DELETE',S)

if sys.argv[1] == 'reinstalado':
    # Banco e tela novos: os projetos voltam da pasta, cada um na área dele, e um deles já abre.
    wait('document.querySelector(".app")?.dataset.area=="code"&&document.querySelector(".title strong")'); shot('26-reinstalado')
    click(el('.side .all')); wait('document.querySelectorAll(".tile").length==3'); print('reinstalar com projetos do Code: ok'); end()
elif sys.argv[1] == 'criar':
    wait('document.body.innerText.includes("Falta a chave")'); shot('01-inicio')
    btn('Cadastrar chave'); wait('document.querySelector(".page-body form")')
    i=xp('//span[text()="Endereço da API"]/following-sibling::input'); clear(i); typ(i,'http://127.0.0.1:8099')
    btn('Salvar provedor'); wait('document.body.innerText.includes("Salvo")')
    # O endereço vem no arquivo por causa do modelo simulado.
    arq=os.path.join(os.environ['HOME'],'provedor.md')
    open(arq,'w').write('- Nome: Minha Anthropic\n- Provedor: Anthropic\n- Endereço: http://127.0.0.1:8099\n- Chave de API: sk-gui-teste\n')
    js('document.querySelector(".page-body .inline").scrollIntoView({block:"center"})'); js('window.tocar=HTMLInputElement.prototype.click;HTMLInputElement.prototype.click=()=>{}'); click(el('.page-body .inline button'))
    # Sob controle do teste o WebKit não abre a janela de arquivos: o arquivo entra pelo campo que ela preencheria.
    # Aberta, ela seria cancelada na hora, então o toque que a abre fica mudo durante esta parte.
    typ(el('body > input[type=file]'),arq); js('HTMLInputElement.prototype.click=window.tocar')
    wait('document.querySelector(".page-body .form-ok")?.innerText.includes("Minha Anthropic: importado")'); os.remove(arq); print('importar provedor: ok')
    assert js('return document.querySelectorAll(".page-body .block input")[0].value')=='Minha Anthropic', 'o cartão não atualizou'
    shot('02-config')
    print('config:',js('return document.querySelector(".page-body .form-error")?.innerText ?? "ok"'), '|', js('return document.querySelector(".page-body p").innerText'))
    arrasta(1,'02-pontinhos'); wait('document.querySelector(".top h1")?.innerText=="Projetos"'); print('pontinhos: ok')
    btn('Novo projeto'); wait('document.querySelector(".sheet input")')
    typ(xp('//span[text()="Nome"]/following-sibling::input'),'O Farol'); typ(el('.sheet textarea'),'Romance no litoral.'); btn('Criar projeto')
    wait('document.querySelector(".title strong")?.innerText=="O Farol"&&!document.querySelector(".sheet")')
    typ(el('.box textarea'),'manda ver no cap 1'); click(el('.send'))
    wait('document.body.innerText.includes("pode ir falando comigo")&&document.querySelector(".work .working")',4); shot('03-trabalhando')
    typ(el('.box textarea'),'tá aí?'); click(el('.send'))
    wait('document.body.innerText.includes("Tô aqui sim")&&!document.body.innerText.includes("O próximo é a chegada")',4); print('conversa durante o trabalho: ok')
    wait('document.body.innerText.includes("O próximo é a chegada ao farol")&&!document.querySelector(".working")'); time.sleep(.5); shot('03-chat')
    btn('Ler 01'); wait('document.querySelector(".viewer h1")?.innerText=="Capítulo 1"'); click(el('.viewer header button')); wait('!document.querySelector(".viewer")'); print('ler pela bolha: ok')
    click(el('.spent')); i=el('.limit input'); clear(i); typ(i,'0,75'); btn('Salvar'); wait('!document.querySelector(".limit")'); click(el('.spent')); wait('document.querySelector(".limit input").value=="0,75"'); btn('Cancelar'); print('limite na conversa: ok')
    click(el('[aria-label="Memória e arquivos"]')); wait('document.querySelector(".panel textarea")?.value.includes("Lívia vai ao farol")'); shot('04-memoria')
    tab=lambda t: click(xp(f'//button[@role="tab"][.="{t}"]'))
    tab('Fichas'); wait('[...document.querySelectorAll(".chips button")].some(b=>b.innerText=="O Farol"&&b.ariaChecked=="true")&&document.querySelector(".card b").innerText=="Lívia"'); shot('05-fichas')
    tab('Arquivos'); wait('document.querySelectorAll(".file").length==3'); shot('06-arquivos')
    btn('Pasta'); typ(el('.confirm input'),'Rascunhos'); btn('Criar pasta'); wait('document.querySelectorAll(".file").length==4')
    click(xp('//li[@class="file"]//button[.//span="capitulos"]')); wait('document.querySelector(".file .row span")?.innerText=="01.md"')
    click(el('[aria-label="Opções de 01.md"]')); shot('07-opcoes'); btn('Renomear'); i=el('.confirm input'); clear(i); typ(i,'um.md'); click(el('.confirm button.primary')); wait('document.querySelector(".file .row span")?.innerText=="um.md"')
    click(el('[aria-label="Opções de um.md"]')); btn('Renomear'); i=el('.confirm input'); clear(i); typ(i,'01.md'); click(el('.confirm button.primary')); wait('document.querySelector(".file .row span")?.innerText=="01.md"')
    click(el('.file .row')); wait('document.querySelector(".viewer h1")?.innerText=="Capítulo 1"'); shot('08-leitura')
    js('history.back()'); wait('!document.querySelector(".viewer")&&document.querySelector(".panel")'); print('explorador: ok')
    print(js('return document.querySelector(".work").innerText')); end()
else:
    wait('document.querySelector(".title strong")?.innerText=="O Farol"&&document.body.innerText.includes("O próximo é a chegada")')
    click(el('[aria-label="Nova conversa"]')); wait('document.querySelector(".hello")'); shot('08-ola')
    assert js('return !document.body.innerText.includes("Falta a chave")'), 'a chave sumiu ao reabrir'
    typ(el('.box textarea'),'onde paramos?'); click(el('.send'))
    wait('document.body.innerText.includes("Agora a Lívia vai ao farol")'); print('ONDE PARAMOS: ok')
    js('''const c=document.createElement("canvas");c.width=c.height=1800;const g=c.getContext("2d");g.fillStyle="#2a9d6f";g.fillRect(0,0,1800,1800);
      const b=Uint8Array.from(atob(c.toDataURL("image/png").split(",")[1]),x=>x.charCodeAt(0)),d=new DataTransfer();d.items.add(new File([b],"quadrado.png",{type:"image/png"}));
      const i=document.querySelector(".composer input[type=file]");i.files=d.files;i.dispatchEvent(new Event("change",{bubbles:true}))''')
    wait('document.querySelector(".pending img")'); shot('08-anexo'); typ(el('.box textarea'),'o que tem aqui?'); click(el('.send'))
    wait('document.body.innerText.includes("Vi a imagem")&&document.querySelector(".sent img")&&!document.querySelector(".pending")'); time.sleep(.3); shot('08-anexado')
    click(el('.sent button')); wait('document.querySelector(".picture img")'); js('history.back()'); wait('!document.querySelector(".picture")'); print('anexo: ok')
    # Personalidade uma vez só; especialidade entra, aparece embaixo da mensagem e sai.
    click(el('[aria-label="Central"]')); btn('Configurações'); click(xp('//button[.//b="Personalidade"]')); wait('document.querySelector(".page-body textarea")'); time.sleep(.5); shot('08b-personalidade')
    btn('Nova especialidade'); typ(xp('(//input[starts-with(@placeholder,"Roteirista")])[last()]'),'Nutrição'); click(xp('(//button[contains(.,"Salvar especialidade")])[last()]'))
    wait('[...document.querySelectorAll(".skill summary b")].some(b=>b.innerText==="Nutrição")'); shot('08c-especialidade')
    js('window.__TAURI_INTERNALS__.invoke("lumna",{cmd:"emma_import",args:{text:"<emma><personalidade>Dengosa.</personalidade><especialidades><especialidade nome=\\"Nutrição\\">Cardápios.</especialidade></especialidades></emma>"}}).then(()=>location.reload())'); time.sleep(1.5); wait('document.querySelector(".hers")')
    click(el('.spent')); wait('[...document.querySelectorAll(".options [role=radio]")].some(b=>b.innerText==="Nutrição")'); assert js('return document.querySelector(".spent").innerText')=='Especialidade automática', 'conversa apareceu como modo'; shot('08c-automatica'); click(el('.spent'))
    click(el('[aria-label="Central"]')); btn('Configurações'); click(xp('//button[.//b="Personalidade"]')); wait('document.querySelector(".page-body textarea")?.value==="Dengosa."')
    click(xp('//summary[.//b="Nutrição"]')); time.sleep(.3); shot('08d-aberta'); click(xp('(//button[.="Remover"])[last()]')); btn('Remover especialidade'); wait('![...document.querySelectorAll(".skill summary b")].some(b=>b.innerText==="Nutrição")'); print('personalidade: ok')
    js('location.reload()'); time.sleep(1.5); wait('document.querySelector(".hers")')
    # Sem serviço de voz o microfone explica o que falta; com ele, grava, vira texto e a resposta sai falada.
    click(el('[aria-label="Gravar áudio"]')); wait('document.querySelector(".composer .note")?.innerText.includes("serviço de voz")'); btn('Agora não')
    assert not js('return document.querySelector(".listen")'), 'ouvir sem voz cadastrada'
    js('const c=window.__TAURI_INTERNALS__.invoke;c("lumna",{cmd:"provider_save",args:{provider:{id:"",name:"Voz de teste",kind:"openai",base_url:"http://127.0.0.1:8099"},key:"k"}}).then(()=>location.reload())'); time.sleep(1.5); wait('document.querySelector(".hers")')
    click(el('[aria-label="Central"]')); btn('Configurações'); click(xp('//button[.//b="Voz"]')); wait('document.querySelector(".page-body select option:nth-child(2)")')
    click(xp('//span[text()="Quem fala"]/following-sibling::select/option[.="Voz de teste"]'))
    for n,v in (('Modelo que fala','fala-1'),('Voz','ana'),('Modelo que ouve','ouve-1')): typ(xp(f'//span[text()="{n}"]/following-sibling::input'),v)
    btn('Salvar voz'); wait('document.querySelector(".page-body .form-ok")'); shot('09-voz')
    ouvir='![...document.querySelectorAll("button")].find(b=>b.innerText.includes("Ouvir a voz")).disabled'
    btn('Ouvir a voz salva'); wait(ouvir); assert not js('return document.querySelector(".page-body .form-error")?.innerText'), 'a voz de teste falhou'
    # A voz própria vem da lista da conta: um serviço fala e o outro continua ouvindo.
    js('const c=window.__TAURI_INTERNALS__.invoke;c("lumna",{cmd:"provider_save",args:{provider:{id:"",name:"Estúdio de voz",kind:"elevenlabs",base_url:"http://127.0.0.1:8099"},key:"k"}}).then(()=>location.reload())'); time.sleep(1.5); wait('document.querySelector(".hers")')
    click(el('[aria-label="Central"]')); btn('Configurações'); click(xp('//button[.//b="Voz"]')); wait('document.querySelector(".page-body select option:nth-child(3)")')
    click(xp('//span[text()="Quem ouve"]/following-sibling::select/option[.="Voz de teste"]')); typ(xp('//span[text()="Modelo que ouve"]/following-sibling::input'),'ouve-1')
    click(xp('//span[text()="Quem fala"]/following-sibling::select/option[.="Estúdio de voz"]')); wait('document.querySelector(".chips button")'); click(xp('//button[@role="radio"][.="Emma"]'))
    btn('Salvar voz'); wait('document.querySelector(".page-body .form-ok")'); wait('document.querySelector(".page-body .dim").innerText.startsWith("Estúdio de voz fala e Voz de teste ouve")'); shot('09b-voz-propria')
    btn('Ouvir a voz salva'); wait(ouvir); assert not js('return document.querySelector(".page-body .form-error")?.innerText'), 'a voz própria falhou'
    print('microfone do sistema:',rq('POST',S+'/execute/async',{'script':'const f=arguments[0];if(!navigator.mediaDevices)return f("sem mediaDevices");navigator.mediaDevices.getUserMedia({audio:true}).then(()=>f("abriu"),e=>f(e.name))','args':[]}))
    js('const c=new AudioContext(),o=c.createOscillator(),d=c.createMediaStreamDestination();o.connect(d);o.start();c.resume();window.som=[c,o,d];MediaDevices.prototype.getUserMedia=async()=>d.stream'); click(el('[aria-label="Central"]')); click(el('.resume')); wait('document.querySelector(".hers")')
    click(el('[aria-label="Gravar áudio"]')); wait('document.querySelector(".recording")?.innerText.includes("0:01")'); shot('09-gravando'); click(el('[aria-label="Enviar áudio"]'))
    wait('document.body.innerText.includes("Ouvi direitinho")'); assert 'tá me ouvindo?' in js('return document.body.innerText'), js('return [...document.querySelectorAll(".mine")].pop().innerText')
    wait('document.querySelector("[aria-label=\\"Parar de falar\\"]")?.innerText.includes("Falando")'); shot('09-falando'); wait('!document.querySelector("[aria-label=\\"Parar de falar\\"]")'); print('áudio: ok')
    typ(el('.box textarea'),'faz devagar'); click(el('.send')); wait('document.querySelector(".work .working")'); shot('09-trabalhando')
    js('document.querySelector(".work .working button").click()'); wait('document.body.innerText.includes("Continuar de onde parou")'); print('parar: ok')
    typ(el('.box textarea'),'faz um app contador'); click(el('.send')); wait('document.querySelector(".run-card")'); shot('12-bolha')
    click(el('.run-card')); wait('document.querySelector(".preview iframe")'); click(el('[aria-label="Fechar prévia"]')); wait('!document.querySelector(".preview")'); print('abrir pela bolha: ok')
    def use(want,tap):
        js('[...document.querySelectorAll(".run-card")].pop().click()'); wait('document.querySelector(".preview iframe")')
        rq('POST',S+'/frame',{'id':{'element-6066-11e4-a52e-4f735466cecf':el('.preview iframe')}})
        wait(f'document.getElementById("b")?.textContent=="{want}"')
        if tap: click(el('#b'))
        assert js('try { parent.document; return false } catch { return true }'), 'a prévia alcança o app'
        time.sleep(.5); rq('POST',S+'/frame',{'id':None})
    use('0',True); shot('12-previa'); click(el('[aria-label="Fechar prévia"]')); wait('!document.querySelector(".preview")')
    use('1',True); wait('document.querySelector(".preview-errors")?.innerText.includes("quebrou")'); shot('13-previa-erro')
    click(el('[aria-label="Fechar prévia"]')); wait('!document.querySelector(".preview")'); print('prévia: ok')
    # Ela diz que fez sem fazer: a frase sai da tela, o app começa por ela, abre o resultado e devolve o defeito.
    typ(el('.box textarea'),'escurece o fundo do app contador'); click(el('.send')); wait('document.body.innerText.includes("começou o trabalho de verdade")'); assert 'Escureci' not in js('return document.body.innerText'), 'a mentira ficou na tela'
    wait('document.body.innerText.includes("agora é escuro")',40); js('document.querySelectorAll("details").forEach(d=>d.open=true)'); t=js('return document.body.textContent')
    assert 'deu erro quando o app abriu' in t and 'sem erro' in t, 'o app não testou: '+t[-900:]
    shot('13b-mentira'); print('mentira barrada e app testado: ok')
    # Conversa solta: entrega o zip no fim.
    arrasta(0); wait('document.querySelector(".hello")&&document.querySelector(".app").dataset.area=="chat"')
    # O aviso diz onde a conversa ficou, e Voltar leva até ela.
    wait('document.querySelector(".moved")?.innerText.includes("em Projetos")'); shot('13-aviso'); btn('Voltar'); wait('document.querySelector(".app").dataset.area=="projetos"&&document.querySelector(".run-card")&&!document.querySelector(".moved")'); print('aviso de troca: ok')
    arrasta(0); wait('document.querySelector(".app").dataset.area=="chat"')
    typ(el('.box textarea'),'faz um app contador'); click(el('.send')); wait('document.querySelector(".delivery")?.innerText.includes("2 arquivos")'); shot('14-entrega')
    print('conversa solta: ok')
    # O Chat manda o pedido para o Code, que trabalha, faz commit e mostra a diferença.
    typ(el('.box textarea'),'manda isso pro code'); click(el('.send')); wait('[...document.querySelectorAll(".results button")].some(b=>b.innerText.includes("Ver no Code"))'); btn('Ver no Code')
    wait('document.querySelector(".code")&&document.querySelector(".title strong")?.innerText=="O Farol"'); print('chat manda pro code: ok')
    wait('[...document.querySelectorAll(".results button")].filter(b=>b.innerText.includes("Ver o que mudou")).length'); js('[...document.querySelectorAll(".results button")].filter(b=>b.innerText.includes("Ver o que mudou")).pop().click()')
    wait('document.querySelector(".diff .code-lines [data-o=\'+\']")'); time.sleep(.4); shot('15-code'); print('code com commit: ok')
    assert js('return !!document.querySelector(".run-card[aria-label=\'Rodar projeto\']")'), 'no Code quem roda é o cartão dela'
    # Outra conversa do mesmo projeto, com nome próprio, para outra parte dele.
    n=js('return document.querySelectorAll(".side .row-wrap").length'); click(el('.top [aria-label="Nova conversa"]')); wait(f'document.querySelectorAll(".side .row-wrap").length=={n+1}&&!document.querySelector(".hers")')
    typ(el('.box textarea'),'faz um app contador verde'); click(el('.send')); wait('document.querySelector(".run-card")&&!document.querySelector(".working")')
    click(el('.side .row[aria-current=true]~[aria-label^="Opções"]')); click(el('.side .row[aria-current=true]~[aria-label^="Renomear"]')); clear(el('.confirm input')); typ(el('.confirm input'),'Backend'); btn('Salvar nome'); wait('document.querySelector(".title small")?.innerText=="Backend"'); time.sleep(.3); shot('16-conversas'); print('duas conversas no Code: ok')
    click(el('[aria-label="Central"]')); wait('document.querySelector(".cards")'); time.sleep(.3); shot('16-central')
    # A tela de um plug-in roda de verdade: a ponte responde, o formulário envia e o dado fica guardado.
    js('[...document.querySelectorAll(".central-open")].find(b=>b.innerText.includes("Lembretes")).click()'); wait('document.querySelector(".plugin-frame")')
    rq('POST',S+'/frame',{'id':{'element-6066-11e4-a52e-4f735466cecf':el('.plugin-frame')}})
    wait('typeof Lumna=="object"&&document.querySelector("form")')
    assert js('try { parent.document; return false } catch { return true }'), 'o plug-in alcança o app'
    js('const [t,q]=document.querySelectorAll("form input");t.value="Regar as plantas";q.value="2030-01-15T10:30";document.querySelector("form button.primary, button.primary").click()')
    wait('document.body.innerText.includes("Regar as plantas")&&document.body.innerText.includes("1 lembrete")'); rq('POST',S+'/frame',{'id':None})
    assert not js('return !!document.querySelector(".plugin-stage .preview-errors")'), 'o plug-in deu erro'
    shot('16-plugin'); click(el('[aria-label="Central"]')); wait('document.querySelector(".cards")'); print('plug-in na tela: ok')
    # Ela cria um chat de voz, o app confere a tela, e nele a conversa vai e volta sem tocar em mais nada.
    js('window.__TAURI_INTERNALS__.invoke("lumna",{cmd:"chat_create",args:{title:"Pedido"}}).then(m=>window.__TAURI_INTERNALS__.invoke("lumna",{cmd:"send",args:{conversation_id:m.conversation.id,text:"construa um chat live",profile_id:m.conversation.profile_id}}).then(()=>window.pedido=m.conversation.id))'); wait('window.pedido')
    fim=lambda: rq('POST',S+'/execute/async',{'script':'const f=arguments[0];window.__TAURI_INTERNALS__.invoke("lumna",{cmd:"conversation_open",args:{id:window.pedido}}).then(d=>f([d.tasks[0].status,d.messages.at(-1).text]),e=>f([String(e),""]))','args':[]})
    for _ in range(60):
        r=fim()
        if r[0]!='running': break
        time.sleep(.5)
    assert r==['done','Criei o plug-in Chat ao vivo, na Central.'], r
    js('location.reload()'); time.sleep(1.5); wait('document.querySelector("[aria-label=Central]")'); click(el('[aria-label="Central"]')); wait('document.querySelector(".cards")')
    # Voz de mentira: fala um segundo e meio, cala dois, e assim por diante.
    js('const c=new AudioContext(),o=c.createOscillator(),g=c.createGain(),d=c.createMediaStreamDestination();g.gain.value=0;o.connect(g).connect(d);o.start();c.resume();for(let i=0;i<60;i++){g.gain.setValueAtTime(.8,c.currentTime+1+i*3.5);g.gain.setValueAtTime(0,c.currentTime+2.5+i*3.5)}window.som=[c,o,g,d];MediaDevices.prototype.getUserMedia=async()=>d.stream.clone()')
    js('[...document.querySelectorAll(".central-open")].find(b=>b.innerText.includes("Chat ao vivo")).click()'); wait('document.querySelector(".plugin-frame")')
    moldura=lambda f: rq('POST',S+'/frame',{'id':{'element-6066-11e4-a52e-4f735466cecf':f} if f else None})
    moldura(el('.plugin-frame')); wait('document.querySelector("#go")'); click(el('#go')); wait('document.body.innerText.includes("Ouvindo")')
    moldura(None); wait('document.querySelector(".mic-on")'); shot('16b-microfone'); moldura(el('.plugin-frame'))
    wait('document.querySelectorAll(".eu").length>=2&&document.querySelectorAll(".ela").length>=2',40); t=js('return document.body.innerText')
    assert 'tá me ouvindo?' in t and 'Tô te ouvindo ao vivo. Pode continuar!' in t, t
    moldura(None); shot('16c-ao-vivo'); assert not js('return !!document.querySelector(".plugin-stage .preview-errors")'), 'o chat ao vivo deu erro'
    # Sair da tela no meio fecha o microfone.
    click(el('[aria-label="Central"]')); wait('document.querySelector(".cards")'); assert not js('return !!document.querySelector(".mic-on")'); print('chat de voz ao vivo: ok')
    # Editar a Central: a chave tira o cartão, e ele volta por ali mesmo.
    click(el('.banner-edit')); wait('document.querySelector(".card-editor")'); click(el('.toggle[aria-label="Notícias"]')); wait('document.querySelector(".toggle[aria-label=\'Notícias\']")?.ariaChecked=="false"'); shot('16-editar')
    click(el('.banner-edit')); wait('document.querySelector(".cards")&&![...document.querySelectorAll(".central-open")].some(b=>b.innerText.includes("Notícias"))'); print('editar a Central: ok')
    btn('Biblioteca'); wait('document.querySelectorAll(".shelf li").length>=3'); time.sleep(.5); shot('17-biblioteca')
    btn('Imagens'); wait('document.querySelector(".shelf img")?.naturalWidth>0&&[...document.querySelectorAll(".thumb")].every(t=>t.dataset.kind=="imagem")'); time.sleep(.3); shot('17-imagens'); print('imagens na biblioteca: ok'); click(el('[aria-label="Voltar"]'))
    # Cada área com a própria lista; os três pontinhos passam o projeto de uma para a outra.
    nomes='[...document.querySelectorAll(".tile b")].map(b=>b.innerText).join()'
    btn('Code'); wait('document.querySelector(".top h1")?.innerText=="Code"&&'+nomes+'=="O Farol"'); time.sleep(.3); shot('18-lista-code')
    click(el('[aria-label="Opções de O Farol"]')); wait('document.querySelector(".menu")'); time.sleep(.3); shot('18-passar'); btn('Passar para Projetos'); wait('document.querySelector(".moved")?.innerText.includes("em Projetos")&&!document.querySelector(".tile")'); time.sleep(.3); shot('18-code-vazio')
    click(el('[aria-label="Central"]'))
    btn('Projetos'); wait('document.querySelector(".tile")'); time.sleep(.4); shot('18-projetos'); click(el('[aria-label="Opções de projetos"]')); btn('Usar uma pasta que já existe'); wait('document.querySelector(".sheet .dim")'); time.sleep(.3); shot('19-vincular'); click(el('.sheet header button'))
    # De dentro do projeto a conversa continua aberta, já no Code.
    click(el('.tile .open')); wait('document.querySelector(".app").dataset.area=="projetos"&&document.querySelector(".title small")'); click(el('.title')); btn('Passar para o Code')
    wait('document.querySelector(".app").dataset.area=="code"&&!document.querySelector(".sheet")&&document.querySelector(".title strong")?.innerText=="O Farol"'); print('passar de uma área para a outra: ok')
    click(el('[aria-label="Central"]')); btn('Personalização'); wait('document.querySelector(".swatches")'); shot('20-visual')
    click(el('[aria-label="Menta"]')); btn('Dunas'); wait('getComputedStyle(document.documentElement).getPropertyValue("--accent")=="#62d6b0"'); shot('21-menta'); btn('Claro'); time.sleep(.5); shot('22-claro'); btn('Escuro')
    btn('Transparentes'); fundo='getComputedStyle(document.querySelector(".sample .buttons button")).backgroundColor'; wait(fundo+'=="rgba(0, 0, 0, 0)"')
    btn('Cor escolhida'); click(el('.color [aria-label="Rosa"]')); wait(fundo+'=="rgb(240, 127, 180)"'); time.sleep(.3); shot('22-botoes'); btn('Com fundo')
    click(el('[aria-label="Índigo"]')); btn('Montanhas'); print('páginas: ok')
    click(el('[aria-label="Voltar"]')); btn('Configurações'); shot('23-config')
    click(xp('//button[.//b="Memória geral"]')); typ(el('[aria-label="Nova lembrança"]'),'Gosta de café'); click(el('[aria-label="Guardar lembrança"]')); wait('document.querySelector(".check")?.innerText.includes("café")'); shot('24-memoria'); print('memória geral: ok')
    # A ideia vira workspace por conversa e a tela acompanha.
    arrasta(0); wait('document.querySelector(".delivery")'); typ(el('.box textarea'),'isso vira workspace'); click(el('.send'))
    wait('document.querySelector(".app").dataset.area=="projetos"&&document.querySelector(".title strong")?.innerText=="Contador"&&!document.querySelector(".working")'); time.sleep(.4); shot('25-workspace'); print('virou workspace: ok')
    # Ela só promete: o app transforma por ela e a tela vai junto, sem inventar trabalho.
    arrasta(0); wait('document.querySelector(".hello")'); typ(el('.box textarea'),'Transforma isso em projeto'); click(el('.send'))
    wait('document.querySelector(".app").dataset.area=="projetos"&&document.querySelector(".title strong")?.innerText=="Transforma isso em projeto"&&!document.querySelector(".working")'); time.sleep(.4)
    assert js('return !document.querySelector(".work")'), 'virar projeto não é trabalho'; shot('25-promessa'); print('promessa cumprida pelo app: ok')
    rq('POST',S+'/window/rect',{'width':400,'height':820}); time.sleep(1); shot('10-celular')
    arrasta(2,'10-segurando'); time.sleep(.3); shot('10-code'); arrasta(1); time.sleep(.3)
    click(el('[aria-label="Central"]')); time.sleep(.4); shot('10-central'); btn('Projetos'); click(el('[aria-label="Opções de Contador"]')); time.sleep(.4); shot('10-passar'); click(el('[aria-label="Fechar"]')); js('history.back()'); time.sleep(.5)
    click(el('[aria-label="Conversas"]')); time.sleep(.5); shot('11-menu')
    js('history.back()'); time.sleep(.5); assert js('return document.querySelector(".app").dataset.view==""'), 'voltar não fechou o menu'
    # Só projetos do Code: é assim que o próximo passo encontra a pasta depois de reinstalar.
    js('const c=(cmd,args={})=>window.__TAURI_INTERNALS__.invoke("lumna",{cmd,args});c("boot").then(b=>Promise.all(b.projects.filter(p=>p.kind=="projeto").map(p=>c("project_move",{id:p.id,kind:"code"})))).then(()=>document.body.dataset.pronto=1)'); wait('document.body.dataset.pronto'); end()
