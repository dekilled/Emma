# Lumna

Agente pessoal que roda dentro do app, no Android, no Windows e no Linux. Só o modelo vem por API. Conversas, memória, fichas e arquivos ficam no aparelho.

## O que esta versão faz

- Três áreas, trocadas pelos pontinhos acima da mensagem (segurar, arrastar e soltar, ou tocar e escolher). A área muda a entrega, nunca o que a Emma pode fazer:
  - **Chat**: conversa solta, fora de qualquer workspace, com um agente só. Entrega um zip. Analisa workspaces sem mexer neles, manda pedidos para um projeto, no Code ou em Projetos, e vira workspace quando você pede.
  - **Projetos**: a Emma divide o pedido entre o mínimo de agentes, aceita ordem nova no meio, pausa e retoma. O app pronto chega como um cartão dela, "Abrir o app".
  - **Code**: abre quantos agentes julgar necessários, e pedidos novos entram na fila da conversa, um de cada vez. Um projeto pode ter várias conversas, uma para cada parte, trabalhando ao mesmo tempo. Cada trabalho termina em um commit no git do projeto, com as diferenças na tela. O git é embutido, não precisa estar instalado.
- Projetos e Code têm cada um a própria lista. Os três pontinhos de um projeto passam ele de uma área para a outra, com pasta, conversas e memória.
- Biblioteca com protótipos, textos, imagens e arquivos de todos os projetos, cada tipo com seu filtro.
- Central, Projetos, Biblioteca, Configurações e Personalização (cor, estilo e cor dos botões, papel de parede, tema, fonte, tamanhos).
- Voz: gravar áudio no botão do microfone e ouvir a Emma. Funciona sozinha com Venice, Gemini ou OpenAI cadastrados. Em Configurações, Voz, dá para usar uma voz própria do ElevenLabs ou do Fish Audio, escolhida na lista da conta, e ouvir por outro serviço. O áudio vira texto no serviço escolhido e não fica guardado.
- Anexos pelo + da mensagem ou colando: a Emma vê imagens e PDFs, lê textos e pode levar o arquivo para dentro do app. Ficam na pasta Anexos do projeto, fora dos commits e do zip de entrega. Máximo de 20 MB cada.
- Memória em três alcances: a geral vale em todas as conversas; a do workspace aparece fora dele só em resumo; a do Code fica no Code, que mostra fora só o que está pronto, o que falta e onde parou. Um workspace pode ser fechado: a memória dele só abre fora dali quando você cita o nome dele, e a conversa que leu também se fecha.
- Chat com streaming, usando Anthropic ou qualquer serviço compatível com OpenAI.
- Ela responde na hora. Criar e mudar arquivos vira um trabalho em segundo plano, com cartão próprio no chat, e a conversa segue livre. Dá para mandar recado para um trabalho que está rodando. O aviso de pronto entra no fim da conversa.
- Projetos com pasta, instruções, conversas, memória e fichas próprias. As fichas são separadas por história.
- A pasta do projeto é um espelho: `Memória do projeto.md` e `Fichas/<história>/` são arquivos comuns, e o que for editado neles por fora entra no app.
- Prévia em tela cheia de apps feitos em HTML, CSS e JavaScript, isolada do Lumna, com os erros na tela e um botão para pedir a correção. Abre pelo botão acima da mensagem ou pelo botão na própria resposta, que também abre os textos gravados.
- Explorador de arquivos no app: criar, renomear, mover, excluir (com cópia em `.lumna/lixeira`), fixar e abrir com o markdown formatado.
- Uma personalidade única e especialidades que você cria e remove (de fábrica: Conversa, História e Código). Por padrão é automático: a conversa não é um modo, e a Emma escolhe a especialidade de cada trabalho. Dá para fixar uma. Modelo e esforço ficam em Avançado.
- Configuração inteira num XML: personalidade, especialidades, modelos, voz, limites e provedores. O arquivo salvo pelo app nunca leva as chaves.
- Memória do projeto (status, feito, pendente, onde paramos, instruções de trabalho), lida em toda tarefa e atualizada pela IA.
- Leitura e escrita de arquivos só dentro da pasta do projeto. A versão anterior de cada arquivo fica em `.lumna/historico`.
- Gasto por tarefa (a resposta e cada trabalho têm o próprio limite), projeto e mês. A tarefa pausa no limite (US$ 2 de fábrica), que se troca ali na conversa ou nas configurações.
- Tempo máximo sem resposta, erro real na tela e retomada do último passo salvo.

### Quando a IA diz que fez e não fez

O que decide não é a palavra que ela usou, é o que mudou: se o pedido era de mexer em algo e o conteúdo dos arquivos continua igual, a resposta volta. App web que ela faz, o próprio app abre escondido, toca nos botões e devolve o erro. História colada na conversa vai para `Textos/`. Se ela insiste, a frase falsa sai da tela e o app começa o trabalho ou diz o que não foi feito. As regras e os limites estão em [docs/recibos.md](docs/recibos.md).

O app confere cada resposta contra o registro das ferramentas e contra o disco. Se ela diz que gravou e nada foi gravado, o texto é descartado e ela precisa fazer ou se corrigir. Se insistir, aparece um aviso. A conferência é específica: atualizar a memória não prova que um capítulo foi escrito, gravar um arquivo não prova os outros, e dizer que leu, atualizou fichas, testou ou commitou também precisa do recibo correspondente. Quando o trabalho começa com uma lista de arquivos esperados, cada arquivo precisa ter sido gravado naquela tarefa e continuar presente e não vazio antes de o aviso de pronto ser aceito. Se gravar arquivos sem atualizar a memória, o app cobra a atualização. Arquivos marcados com o alfinete acompanham toda tarefa e, se forem grandes demais, precisam ser lidos antes de qualquer escrita.

Ao trocar de área pelos pontinhos, um aviso diz onde a conversa ficou e tem um botão Voltar.

A conferência de frases é por palavras em português e pode errar para os dois lados. O registro de ações embaixo de cada resposta vem do app, não do modelo.

## Plug-ins

Mini-apps dentro do Lumna. Os ativos moram na Central, ao lado das funcionalidades; o lápis da Central reordena tudo e acende/apaga botões (o botão **Plug-ins** nunca apaga: é a porta de criar, editar e apagar). Na página **Plug-ins** você cria com a Emma descrevendo a ideia em fala natural — sem nome de função nem detalhe de código; por dentro ela planeja, cria, corrige apontamentos de qualidade da tela, lê de volta para conferir e só então responde com o que o plug-in faz, o que ele pode acessar e alguma limitação. O recibo da ferramenta, conferido no disco, é a prova que o ledger aceita. Também dá para criar na mão, importa/exporta um pacote `.lumna-plugin.json` (`{"format": "lumna-plugin", "manifest": …, "html": …}`), configura, edita e apaga. De fábrica vêm **Lembretes** e **Notícias** (feed RSS configurável); são plug-ins comuns, editáveis e apagáveis.

Plug-in apagado continua visível e esmaecido na Central, mas não abre e some das ferramentas da Emma; reacende pelo lápis da Central ou na página Plug-ins. As ferramentas declaradas por plug-ins ativos entram no catálogo dela como `plugin_<id>_<nome>` (também dá para chamar com `plugin_call`), e toda chamada fica registrada como ação.

A tela do plug-in roda isolada em tela cheia (iframe sandbox transparente sobre o papel de parede, sem acesso ao app, às chaves ou aos seus arquivos) e recebe o tema: variáveis CSS `--bg`, `--card`, `--raise`, `--line`, `--text`, `--dim`, `--accent`, `--on-moon`, `--font`, mais classes prontas (`.screen`, `.hero`, `.panel`, `.rows`, `.chips`, `.empty`) para já nascer no visual do app. A ponte é `window.Lumna`, mediada por permissão declarada no manifesto. O microfone e a voz do navegador não funcionam na moldura; se o código tentar usar, o app avisa e oferece pedir a correção.

A lista do que o app faz, que a Emma lê em toda conversa, fica em `crates/core/src/app.md`; função nova entra lá também.

Ponte:

- `storage` — `Lumna.storage.get/set/list/delete`: dados próprios do plug-in (até 1 MB).
- `http` — `Lumna.http(url)`: GET pelo lado nativo (sem CORS), só http/https público, resposta até 2 MB.
- `notify` — `Lumna.notify(titulo, texto)`: notificação do sistema.
- `voice` — `Lumna.voice.listen({onLevel, silence})` abre o microfone pelo app, espera a pessoa parar de falar e devolve o texto; `say(texto)` fala com a voz da Emma; `stop()`, `hush()` e `status()`. O app mostra um botão vermelho enquanto o microfone está aberto e fecha tudo ao sair da tela.
- `emma` — `Lumna.emma.ask(texto, {speak, onText, about})` conversa com a Emma numa conversa própria do plug-in, que aparece no Chat; com `speak`, ela já vai falando enquanto escreve. `emma.stop()` interrompe. Usa o modelo configurado, então conta no gasto.
- `Lumna.settings()`: as configurações atuais (não precisa de permissão).

Manifesto (exemplo completo):

```json
{
  "id": "lembretes", "name": "Lembretes", "icon": "⏰", "version": "1.0.0",
  "description": "Lista de lembretes com horário.",
  "permissions": ["storage", "notify"],
  "settings": [{"key": "feed_url", "label": "URL do feed", "kind": "text", "default": "https://exemplo.com/rss"}],
  "tools": [
    {"name": "add_reminder", "description": "Adiciona um lembrete com texto e horário ISO.",
     "input_schema": {"type": "object", "properties": {"text": {"type": "string"}, "at": {"type": "string"}}, "required": ["text", "at"]},
     "action": {"kind": "storage_append", "key": "reminders"}},
    {"name": "latest", "description": "Busca o feed configurado.",
     "input_schema": {"type": "object", "properties": {}},
     "action": {"kind": "http_get", "url": "{{settings.feed_url}}"}}
  ]
}
```

Ações declarativas das ferramentas: `storage_get`, `storage_set`, `storage_append`, `storage_delete` (com `key`), `http_get` (com `url`, aceita `{{settings.x}}` e `{{input.x}}`) e `notify` (com `title`/`body`). Cada ação exige a permissão correspondente declarada; o app valida manifesto, tamanhos (HTML até 512 KB) e ids antes de gravar. Os plug-ins moram na pasta de dados do app (`plugins/<id>/`: `manifest.json`, `index.html`, `data.json`, `state.json`).


## Importar provedor

Em Configurações, "Importar provedor" lê um arquivo `.md` ou `.xml`, e "Salvar arquivo modelo" cria um para preencher:

```md
- Nome: Minha Anthropic
- Provedor: Anthropic
- Chave de API: COLE_SUA_CHAVE_AQUI
```

```xml
<provedores>
  <provedor>
    <nome>Minha Venice</nome>
    <servico>Venice</servico>
    <chave>COLE_SUA_CHAVE_AQUI</chave>
    <modelo>nome-do-modelo; 0,20; 0,90</modelo>
  </provedor>
</provedores>
```

A chave vai para o cofre do sistema. O app não copia o arquivo, e esconde do modelo tanto arquivos de provedor quanto chaves cadastradas que apareçam em outro texto.

## Limites conhecidos

- O gasto com voz não entra na soma nem no limite do app, só na conta do serviço.
- Imagem só funciona com modelo que enxerga. PDF funciona com Anthropic e com a API da OpenAI; nos outros serviços compatíveis, a Emma avisa que não abre.
- Conectores ainda não existem. A Central mostra o botão apagado.
- A mensagem que cita o nome de um workspace fechado já conta como pedido para abrir. Os arquivos dele continuam aparecendo na Biblioteca.
- O projeto pode ser clonado de um repositório HTTPS e conectado a um remoto na aba de versões: buscar, puxar e enviar acontecem no aparelho, com o token guardado no cofre do sistema e nunca dentro da pasta. Puxar com mudança sem commit é recusado, merge sem conflito é feito sozinho e conflito é nomeado sem gravar nada. Memória, fichas e arquivos com chave de API ficam fora dos commits. Em um repositório que já era seu, só pedidos feitos no Code viram commit.

- No Android não há terminal nem execução de código. Os projetos ficam em `Documentos/Lumna` depois que o acesso aos arquivos é liberado, e voltam inteiros se o app for reinstalado. Sem liberar, ficam na área do app e somem com ele. A chave de API sempre precisa ser digitada de novo.
- No Linux, sem GNOME Keyring ou KWallet, a chave de API vale só até fechar o app.
- O gasto é calculado pelos preços cadastrados. Quando o provedor não informa o consumo, ou a resposta cai no meio, o app estima.
- A prévia só roda o que funciona no navegador. Servidor em Node, Python e afins não roda. O `localStorage` do app da prévia fica em `.lumna/previa.json`; IndexedDB e cookies não funcionam ali.
- Se a mesma ficha mudar no app e no arquivo ao mesmo tempo, vale o arquivo. Apagar uma ficha por fora não a exclui; pelo app, sim.
- Geração de imagem ainda não existe. O motor já roda tarefas em paralelo e o banco já registra um diário de mudanças.

## Instalar

No Android, o caminho normal é o próprio app: em Configurações, Atualizações, ele verifica a última versão publicada, baixa conferindo o SHA-256 e abre o instalador. As versões publicadas ficam nas releases do repositório, com o `Lumna-arm64.apk` e o `update.json` que o app lê. Os instaladores de teste continuam saindo em Actions, na execução mais recente de "Testes e instaladores", em Artifacts.

| Sistema | Arquivo |
|---|---|
| Android 8 ou mais novo, arm64 | `.apk` |
| Windows | `.exe` |
| Debian, Ubuntu | `.deb` |
| Fedora | `.rpm` |
| Arch, x86_64 e arm64 | `PKGBUILD` e `.tar.gz` juntos na mesma pasta, depois `makepkg -si` |

Para o APK novo atualizar o anterior, ele precisa ter sempre a mesma assinatura. A chave fixa fica nos segredos do repositório `ANDROID_KEYSTORE_B64` (o arquivo em base64) e `ANDROID_KEYSTORE_PASS`, com uma cópia guardada fora do GitHub: se ela se perder, nenhum APK novo atualiza o instalado. Sem os segredos, o APK de teste sai como `Lumna-teste` e exige desinstalar o anterior; a publicação de versão, essa sim, para e não publica nada. Com o acesso aos arquivos liberado, desinstalar não apaga os projetos.

## Lançar uma versão

1. Suba a versão em `src-tauri/tauri.conf.json`, `package.json`, `Cargo.toml` e `APP_VERSION` em `src/api.ts` (o `versionCode` do Android sai da versão, então ele sempre cresce junto).
2. Junte a mudança na branch ativa.
3. Marque a tag da versão e envie: `git tag v0.3.0 && git push origin v0.3.0`. Também dá para disparar o workflow "Publicar versão" na mão, escrevendo as notas que aparecem no app.
4. O workflow confere que a tag bate com a versão, exige a chave fixa, assina o APK, gera o `update.json` com versão, `versionCode` lido do próprio APK e SHA-256, e publica a release. Quem já tem o app recebe a novidade em Configurações, Atualizações.

## Desenvolver

```bash
npm install
npx tauri dev                # abre o app
cargo test -p lumna-core     # testes do núcleo
```

| Pasta | Conteúdo |
|---|---|
| `crates/core` | Banco, memória, arquivos, provedores e motor de tarefas |
| `src-tauri` | Casca do app, cofre de chaves e projeto Android |
| `src` | Telas em React |
| `tests/e2e` | Roteiro de tela com um modelo simulado |
