# Validação

## Automação

Testes JVM cobrem confinamento de arquivos (incluindo links simbólicos), tamanho máximo, recuperação de trechos, saída/exit code de shell, cancelamento antes do comando, limite de saída, validação de endpoints, bloqueio de ferramentas por nível, espera por permissão, negação, cancelamento pendente, passagem de resultado ao modelo e fechamento de chamadas interrompidas sem repetição.

O provedor HTTP dos testes é simulado no loopback. Não comprova qualidade de respostas, compatibilidade com um modelo específico, MCP em servidor real ou desempenho em aparelhos.

Base 0.1.0 validada localmente em 26/12/2026: **18 testes passaram, nenhuma falha; `lintDebug` sem erros (três avisos não bloqueantes); `assembleDebug` gerou APK assinado para depuração.** Ambiente Linux, JDK 17, Gradle 8.9 e SDK 35. MCP foi testado com servidor simulado incluindo sessão, paginação e SSE com evento inicial vazio; não com servidor externo real. A compilação e testes automatizados não substituem teste de instalação/interface no Android.

Atualização 0.1.1: suite ampliada para cobrir escritas sem pop-up (inclusive perfis antigos), revisões consecutivas, confirmação opcional, escrita bloqueada no nível 0, confinamento de caminhos, confirmação herdada por delegados, história entregue direto no chat e aprovação de terminal. Resultados estão na execução GitHub Actions do commit correspondente. Os testes de história usam resposta simulada: verificam o fluxo do app, não a obediência de todo modelo ao prompt.

## Teste manual no celular

1. Instale o APK de uma execução verde. Abra sem configuração: confira explicação de como configurar o modelo.
2. Cadastre um endpoint, modelo e chave válida quando necessário. Converse, feche e reabra o app; confira persistência.
3. Em nível 0, peça criação de arquivo. O modelo pode explicar limitação; nenhuma ferramenta de escrita deve executar.
4. Em nível 1, deixe a confirmação de escrita desmarcada. Peça `src/teste.txt`, depois uma revisão: ambas devem salvar sem pop-up. Marque **Pedir confirmação antes de salvar cada arquivo**, repita, negue e confira que o arquivo não mudou; repita permitindo e confira a alteração. Faça isso também com um agente configurado na versão anterior, que deve usar o novo padrão sem editar seu perfil.
5. Em nível 2, peça `pwd` e aprove. Confira o diretório privado. Peça `echo teste`, negue e confira resultado da negação.
6. Peça uma pergunta via `ask_user`. Feche sem responder; isso não pode permitir nenhuma ação.
7. Crie segundo agente e peça delegação. Confira identificação no registro e teto de permissão herdado.
8. Peça uma história curta: ela deve vir diretamente no chat, sem perguntar se pode escrever e sem exigir arquivos de continuidade. Depois peça uma história longa explicitamente salva em arquivos e use `historia/CONTINUIDADE.md`. Retome em outra execução e confira personagens/regras. Avalie coerência; não há avaliação automática de contradições nesta versão.
9. Importe texto e peça uma informação contida nele. Confira fonte do trecho pelo `search_files`.
10. Anexe imagem a modelo de visão. Use ditado e leitura TTS. Recursos dependem do modelo e componentes do Android.
11. Configure MCP compatível 2025-11-25. Confira aprovação da conexão, listagem e consentimento para cada chamada. Teste recusa, expiração e falha de sessão.
12. Durante um pop-up, gire o aparelho: pedido precisa continuar aguardando. Encerre o processo e reabra: nenhuma ferramenta deve ser repetida automaticamente.
13. Cancele um loop pendente e um comando demorado. Confira ausência de novas ações e resultados já produzidos. Rede pode aguardar até timeout; efeitos anteriores não são revertidos.
14. Exporte o projeto ZIP para o armazenamento escolhido. Confira arquivos/conversa/registro e ausência de configuração/chaves de API.

## Ainda não validado

Instalação, interface e uso em aparelho físico ou emulador; Android Keystore em dispositivo; ditado/TTS do aparelho; execução shell real no Android; provedores e MCP externos; bateria, memória, grandes históricos e encerramento em segundo plano.
