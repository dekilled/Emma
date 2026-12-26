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

## Etapas

1. **Base implementada e compilada; testes em aparelho pendentes:** Android nativo, chat único, vários agentes, loop limitado, projetos, permissões, ferramentas, contexto lexical, visão por provedor, voz Android, MCP parcial e CI.
2. **Confiabilidade e experiência:** testes em aparelhos, streaming/cancelamento de rede, serviço em primeiro plano, seleção/nomeação/exclusão de projetos e agentes, respostas estruturadas, diffs e comparação de versões, paginação de histórico, relatórios de verificação de artefatos, orçamento por tokens/custos.
3. **Memória e histórias:** embeddings e recuperação híbrida, memória por agente, importação PDF, bíblia narrativa com entidades/cronologia estruturadas e detecção de contradições. A primeira base já fornece arquivos de continuidade, sem afirmar detecção automática de contradições.
4. **Multimodal:** geração e edição de imagens, áudio e vídeo por provedores explicitamente configurados; rastreamento de jobs e arquivos gerados; STT/TTS por API e controles por capacidade.
5. **Android avançado:** inferência no aparelho, ponte Termux autenticada, MCP stdio e autenticação adicional. Estudar isolamento real de ferramentas e acesso via SAF a diretórios externos antes de ampliar permissões.
6. **Colaboração entre agentes:** agendamento paralelo com bloqueios de arquivos, cancelamento de grupos, resultados versionados e revisão independente.

## Validação

Validação local: 18 testes passaram, lint sem erros e APK de depuração gerado. Resultados e limites desta entrega são registrados em `docs/TESTE_ANDROID.md`. CI é a evidência para o APK do commit correspondente. Chamadas reais de provedores, qualidade narrativa, desempenho em celular e integrações MCP externas exigem testes adicionais.
