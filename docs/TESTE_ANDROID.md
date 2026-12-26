# Validação

## Automação

Testes JVM cobrem confinamento de arquivos (incluindo links simbólicos), tamanho máximo, recuperação de trechos, saída/exit code de shell, cancelamento antes do comando, limite de saída, validação de endpoints, bloqueio de ferramentas por nível, espera por permissão, negação, cancelamento pendente, passagem de resultado ao modelo e fechamento de chamadas interrompidas sem repetição.

O provedor HTTP dos testes é simulado no loopback. Não comprova qualidade de respostas, compatibilidade com um modelo específico, MCP em servidor real ou desempenho em aparelhos.

Status local em 26/12/2026: **18 testes passaram, nenhuma falha; `lintDebug` sem erros (três avisos não bloqueantes); `assembleDebug` gerou APK assinado para depuração.** Ambiente Linux, JDK 17, Gradle 8.9 e SDK 35. MCP foi testado com servidor simulado incluindo sessão, paginação e SSE com evento inicial vazio; não com servidor externo real. A compilação e testes automatizados não substituem teste de instalação/interface no Android.

## Teste manual no celular

1. Instale o APK de uma execução verde. Abra sem configuração: confira explicação de como configurar o modelo.
2. Cadastre um endpoint, modelo e chave válida quando necessário. Converse, feche e reabra o app; confira persistência.
3. Em nível 0, peça criação de arquivo. O modelo pode explicar limitação; nenhuma ferramenta de escrita deve executar.
4. Em nível 1, peça `src/teste.txt`. Negue o pop-up e confira ausência do arquivo. Repita permitindo e confira conteúdo no editor e registro.
5. Em nível 2, peça `pwd` e aprove. Confira o diretório privado. Peça `echo teste`, negue e confira resultado da negação.
6. Peça uma pergunta via `ask_user`. Feche sem responder; isso não pode permitir nenhuma ação.
7. Crie segundo agente e peça delegação. Confira identificação no registro e teto de permissão herdado.
8. Peça uma história longa e salve continuidade em `historia/CONTINUIDADE.md`. Retome em outra execução e confira personagens/regras. Avalie coerência; não há avaliação automática de contradições nesta versão.
9. Importe texto e peça uma informação contida nele. Confira fonte do trecho pelo `search_files`.
10. Anexe imagem a modelo de visão. Use ditado e leitura TTS. Recursos dependem do modelo e componentes do Android.
11. Configure MCP compatível 2025-11-25. Confira aprovação da conexão, listagem e consentimento para cada chamada. Teste recusa, expiração e falha de sessão.
12. Durante um pop-up, gire o aparelho: pedido precisa continuar aguardando. Encerre o processo e reabra: nenhuma ferramenta deve ser repetida automaticamente.
13. Cancele um loop pendente e um comando demorado. Confira ausência de novas ações e resultados já produzidos. Rede pode aguardar até timeout; efeitos anteriores não são revertidos.
14. Exporte o projeto ZIP para o armazenamento escolhido. Confira arquivos/conversa/registro e ausência de configuração/chaves de API.

## Ainda não validado

Instalação, interface e uso em aparelho físico ou emulador; Android Keystore em dispositivo; ditado/TTS do aparelho; execução shell real no Android; provedores e MCP externos; bateria, memória, grandes históricos e encerramento em segundo plano.
