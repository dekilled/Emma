# Emma · Android

Chat agêntico nativo para Android, com projetos locais, agentes configuráveis e execução de ferramentas com permissões. Primeira base funcional, versão **0.1.1**; não representa a conclusão de todas as capacidades planejadas.

## Instalar

1. Abra **Actions → Android APK** neste repositório.
2. Escolha uma execução **verde** e baixe o artefato **Emma-Android-debug**.
3. Extraia `app-debug.apk`, transfira para o celular e autorize a instalação por esse aplicativo de origem.
4. Abra Emma → **Agentes → Emma → Editar configuração**.
5. Informe a URL base **terminada em `/v1`**, o nome exato do modelo e, se necessário, a chave.

Requer Android 8.0 ou superior. O APK de depuração é para testes; não há publicação na Play Store. O arquivo só estará disponível quando a execução de build terminar com sucesso. Não há modelo ou chave incluídos.

### Modelo local via Ollama

Exemplo: `http://192.168.1.10:11434/v1`, com o nome de um modelo instalado no computador. O servidor precisa aceitar conexões do telefone na mesma rede. O modelo precisa suportar chamadas de ferramentas para executar ações e visão para interpretar anexos. `localhost` no celular é o próprio celular. Nesta versão, “local” significa servidor externo local/LAN; **não há inferência embarcada no APK**.

### Modelos de API

Use um servidor com `/chat/completions` e ferramentas no formato compatível com OpenAI. APIs que exigem outros protocolos precisam de adaptadores futuros. O chat, anexos e contexto recuperado são enviados ao provedor escolhido; não há fallback silencioso para outro servidor. O modo de resposta é completo, sem streaming de tokens nesta versão.

## O que já existe no código

- Uma conversa para texto, histórias, planos e código, com histórico local por projeto. Histórias podem ser entregues diretamente no chat; não exigem criar arquivos nem pedir autorização para escrever a resposta.
- Cadastro de vários agentes: personalidade/system prompt, modelo, endpoint, chave, nível de permissão e servidor MCP próprios.
- Loop de chamadas de ferramentas: até 18 requisições de modelo e 36 ferramentas por execução, compartilhadas entre agentes; até duas camadas de delegação, sequenciais.
- Três níveis máximos de permissão. Nos níveis 1 e 2, salvar arquivos dentro do projeto não abre pop-ups por padrão. A opção **Pedir confirmação antes de salvar cada arquivo** reativa esse controle por agente. Terminal, criação de ferramentas e MCP mantêm confirmação individual. Nenhum agente pode elevar a permissão herdada.
- Pop-ups de perguntas e aprovação; negar ou fechar um pedido nunca equivale a permitir.
- Listagem, leitura, escrita, editor e busca local por trechos, com fonte do trecho. RAG **lexical**, sem embeddings nesta etapa.
- Catálogo de arquivos atualizado automaticamente após escritas pelas ferramentas/editor e após comandos de terminal concluídos; plano e continuidade narrativa em arquivos de projeto.
- Ferramentas shell criadas pelo próprio agente, registradas somente após aprovação e executadas somente após nova aprovação.
- MCP HTTP experimental, fixado no protocolo **2025-11-25**: inicialização, paginação de ferramentas e chamadas com respostas JSON ou SSE simples. Sem stdio, OAuth, reconexão SSE, sampling ou solicitações iniciadas pelo servidor. Servidores que exigem essas funções não são compatíveis.
- Imagens anexadas ao chat para modelos com visão, redimensionadas antes do envio.
- Ditado pelo reconhecedor instalado no Android e TTS pela voz instalada. Disponibilidade/offline dependem desses componentes do aparelho.
- Importação de texto UTF-8; exportação ZIP de arquivos, conversa e registro de execução. Sem chaves de configuração no ZIP.
- Configurações dos agentes cifradas com AES-GCM e chave no Android Keystore. Dados no armazenamento privado, backup do aplicativo desativado.
- Registro de ações, erros e resultados. Após encerramento do processo, ferramentas interrompidas não são repetidas automaticamente.

## Permissões e limites reais

| Nível | Pode solicitar |
|---|---|
| 0 · Consulta | Listar, ler e pesquisar arquivos; perguntar; delegar com o mesmo teto |
| 1 · Arquivos | Tudo acima + salvar no projeto sem pop-up por padrão; MCP pede aprovação |
| 2 · Terminal | Tudo acima + comandos shell e criação/execução de ferramentas com aprovação |

Agentes existentes sem a nova opção `confirmWrites` usam escrita sem confirmação nos níveis 1 e 2. O nível 0 continua somente consulta; nenhum nível existente é elevado automaticamente. Para ativar a confirmação individual, abra **Agentes → agente → Editar configuração** e marque a opção de confirmação de escrita. Delegados herdam a confirmação quando a coordenadora a exige.

O terminal usa `/system/bin/sh` com o UID do aplicativo. Isso **não** oferece root, acesso irrestrito ao Android ou Termux. O diretório inicial do shell **não é uma barreira de segurança**: uma ação aprovada pode acessar todo o sandbox do app e a rede. MCP executa no servidor remoto e tem o alcance desse servidor; o pop-up identifica o endereço, ferramenta e argumentos. Dados enviados ao modelo não podem conceder permissões.

Comandos têm limite de 20 segundos e 32 KB de saída. A interrupção do processo principal não garante encerrar processos filhos destacados nem reverter efeitos já produzidos. Cancelar uma chamada de rede impede novas ações locais depois que a resposta voltar, mas não cancela a computação no servidor; timeout de leitura de 90 segundos. Aprovações expiram em 10 minutos. O app não usa serviço em primeiro plano; Android pode encerrar uma execução em segundo plano. Rotação mantém o núcleo enquanto o processo existir; anexos ainda não enviados precisam ser selecionados novamente após recriar a tela.

As ferramentas de arquivo rejeitam caminhos absolutos, travessia e links simbólicos externos. Arquivos de texto têm limite de 512 KB; a busca percorre até 250 arquivos, profundidade 10 e orçamento de 2 MB. Histórico enviado ao modelo preserva grupos de chamadas de ferramentas e omite turnos antigos quando necessário; os arquivos sustentam a continuidade. Não há garantia de precisão só por usar um prompt: a interface expõe resultados e falhas, e o modelo ainda pode errar.

## Ainda a implementar

Veja o catálogo principal [docs/CATALOGO.md](docs/CATALOGO.md): inferência embarcada, geração de imagem/áudio/vídeo, adaptadores nativos de provedores, embeddings, streaming, execução em primeiro plano, integração Termux, operações em paralelo e testes em aparelhos. Estes itens **não são simulados na UI**.

## Desenvolver

Android Studio com SDK 35, JDK 17 e Gradle 8.9. O projeto usa Android Gradle Plugin 8.7.3 e UI nativa em Java, sem bibliotecas de interface em runtime. Configure o SDK em `local.properties` ou `ANDROID_HOME`.

```sh
./gradlew testDebugUnitTest lintDebug assembleDebug
```

O Gradle Wrapper está incluído. O workflow instala Gradle/SDK e publica o APK após testes e lint. Builds de depuração feitos em máquinas diferentes podem usar assinaturas diferentes; exporte os projetos antes de trocar de origem se a instalação exigir remover a versão anterior. Os testes usam provedor HTTP simulado; não consomem chaves nem validam a qualidade de um modelo real.

## Documentação técnica

- [Catálogo e status](docs/CATALOGO.md)
- [Arquitetura, contexto e permissões](docs/ARQUITETURA.md)
- [Roteiro de teste no Android](docs/TESTE_ANDROID.md)
- [Documentação AGP 8.7](https://developer.android.com/build/releases/agp-8-7-0-release-notes)
- [Transporte MCP 2025-11-25](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports)
