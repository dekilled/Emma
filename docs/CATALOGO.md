# Emma · catálogo principal

Este documento é o ponto de entrada do projeto. Atualize-o em cada alteração de recursos, arquitetura ou status de validação. Não marque itens pendentes como implementados.

## Estrutura

| Caminho | Responsabilidade |
|---|---|
| `app/src/main/java/dev/lumna/emma/MainActivity.java` | Chat nativo, agentes, projetos, editor, anexos, voz, exportação e pop-ups |
| `app/src/main/java/dev/lumna/emma/Engine.java` | Execução serial, delegação, contexto, permissões, registro e recuperação |
| `app/src/main/java/dev/lumna/emma/Network.java` | HTTP compatível com OpenAI e subconjunto MCP 2025-11-25 |
| `app/src/main/java/dev/lumna/emma/Store.java` | Persistência atômica e configurações cifradas no Keystore |
| `app/src/main/java/dev/lumna/emma/core/Workspace.java` | Arquivos confinados, catálogo automático e recuperação lexical |
| `app/src/main/java/dev/lumna/emma/core/Terminal.java` | Comandos, limite de saída, timeout e cancelamento |
| `app/src/test/` | Testes de arquivos, shell, execução e aprovações com provedor simulado |
| `gradlew`, `gradle/wrapper/` | Build reproduzível com Gradle 8.9 |
| `.github/workflows/android.yml` | Testes, lint, build e artefato APK; SDK com pacotes explícitos |
| `docs/ARQUITETURA.md` | Decisões e contratos atuais |
| `docs/TESTE_ANDROID.md` | Testes manuais e limitações de validação |

## Atualização 0.1.1

- Histórias e conversa são respondidas direto no chat; o prompt não exige arquivos de continuidade para cada mensagem.
- Escritas no projeto são automáticas nos níveis 1 e 2. A confirmação por arquivo é opcional (`confirmWrites`, padrão desativado também para perfis antigos). O nível de permissão salvo é preservado.
- A confirmação exigida pela coordenadora é herdada pelos agentes delegados; não modifica o perfil salvo do delegado.
- Terminal, registro de ferramentas e MCP mantêm suas confirmações próprias.
- Tela de agentes explica o alcance da escrita e permite reativar a confirmação individual.
- Versão Android incrementada para 0.1.1 (código 2); regressões de permissões e fluxo de história incluídas na suite do CI.

## Etapas

1. **Base implementada e compilada; testes em aparelho pendentes:** Android nativo, chat único, vários agentes, loop limitado, projetos, permissões, ferramentas, contexto lexical, visão por provedor, voz Android, MCP parcial e CI.
2. **Confiabilidade e experiência:** testes em aparelhos, streaming/cancelamento de rede, serviço em primeiro plano, seleção/nomeação/exclusão de projetos e agentes, respostas estruturadas, diffs e comparação de versões, paginação de histórico, relatórios de verificação de artefatos, orçamento por tokens/custos.
3. **Memória e histórias:** embeddings e recuperação híbrida, memória por agente, importação PDF, bíblia narrativa com entidades/cronologia estruturadas e detecção de contradições. A primeira base já fornece arquivos de continuidade, sem afirmar detecção automática de contradições.
4. **Multimodal:** geração e edição de imagens, áudio e vídeo por provedores explicitamente configurados; rastreamento de jobs e arquivos gerados; STT/TTS por API e controles por capacidade.
5. **Android avançado:** inferência no aparelho, ponte Termux autenticada, MCP stdio e autenticação adicional. Estudar isolamento real de ferramentas e acesso via SAF a diretórios externos antes de ampliar permissões.
6. **Colaboração entre agentes:** agendamento paralelo com bloqueios de arquivos, cancelamento de grupos, resultados versionados e revisão independente.

## Validação

Validação local da base 0.1.0: 18 testes passaram, lint sem erros e APK de depuração gerado. Resultados e limites desta entrega são registrados em `docs/TESTE_ANDROID.md`. CI é a evidência para o APK do commit correspondente. Chamadas reais de provedores, qualidade narrativa, desempenho em celular e integrações MCP externas exigem testes adicionais.

## Conversa durante a execução

O seletor acima do compositor abre Projetos, Chat e Código. Durante uma tarefa, Projetos envia mensagens à coordenadora em uma segunda conexão ao modelo. O executor consulta as orientações recentes na próxima chamada. Código mantém pedidos em ordem por projeto e pausa após interrupções. O histórico e os pedidos pendentes sobrevivem à reabertura do app. A execução depende do processo Android ativo.

Status abre em pop-up. Respostas contendo bloco HTML oferecem Testar protótipo em um visualizador local com JavaScript, rede e arquivos do aparelho bloqueados e sem ponte nativa.

## Chat 0.2.1

As mensagens usam CommonMark e tabelas com Markwon. Blocos de código no corpo principal têm cópia integral, rolagem horizontal e leitura ampliada. Blocos HTML da assistente oferecem o protótipo junto ao código. O histórico guarda o Markdown original.

## Chat 0.2.2

Protótipos HTML interativos dentro da mensagem. Um indicador diferencia resposta da coordenadora, trabalho da executora e espera por aprovação. O Chat usa uma conversa persistida e uma chamada de delegação que envia tarefas ao executor serial com o mesmo perfil e permissões. Respostas finais chegam ao histórico da conversa. Pedidos novos ao modelo da coordenadora podem ocorrer durante a execução.

## Chat 0.2.3

Depois de delegar, a coordenadora recebe o resultado da chamada de ferramenta e gera uma resposta enquanto a executora trabalha. Cada turno inclui o pedido em andamento, eventos recentes, fila e decisão pendente. Orientações acompanham a execução identificada até sua próxima chamada. No Chat, decisões pendentes ficam acessíveis por botão, deixando a conversa disponível.
