# Arquitetura

Uma Activity nativa observa um núcleo de execução que vive no processo do aplicativo. O núcleo não retém a Activity após sua destruição. Há uma fila única de trabalho: evita sobreposição de ações e mantém delegação sequencial com orçamento global. Não há serviço persistente nem garantia de execução quando Android encerra o processo.

## Fluxo

1. Usuário escolhe agente/projeto e envia texto e imagem opcional.
2. Persiste a mensagem antes de consultar o modelo.
3. Monta system prompt com personalidade, regras de evidência e recuperação local.
4. Acrescenta catálogo e trechos relevantes como dados explicitamente não confiáveis.
5. Envia contexto e schemas de ferramentas disponíveis ao endpoint escolhido.
6. Persiste resposta do modelo. Para cada chamada, verifica nível no executor, mesmo se o modelo inventar um nome.
7. Se a ação exige permissão, publica pedido com argumentos concretos. Fechar, negar, cancelar ou expirar não permite a ação.
8. Executa, persiste o resultado com `tool_call_id` e o envia ao modelo no próximo passo.
9. Encerra quando houver resposta final, cancelamento, falha ou orçamento esgotado.

Decisões e resultados aparecem no registro. Não se exige exposição de raciocínio privado. Prompts incentivam testes e verificação, mas o runtime não declara que uma resposta final equivale à correção do projeto.

## Persistência

```text
files/
  agents.enc                 # perfis e segredos cifrados AES-GCM
  state.json                 # seleção de agente/projeto
  projects/<uuid>/
    history.json             # mensagens, eventos, marcador de execução
    tools.json               # ferramentas shell aprovadas
    runs/<uuid>.json         # transcrições de delegações
    files/                   # workspace acessível às ferramentas de arquivo
      CATALOGO.md
      PLANO.md
      historia/CONTINUIDADE.md
      src/...
      referencias/...
```

O armazenamento está no sandbox privado do Android, sem permissão ampla de arquivos. Exportação SAF grava ZIP escolhido pelo usuário e inclui conversas; importação copia documentos para o projeto. Chaves não entram na exportação. Cifrar perfis protege armazenamento em repouso, não protege dados de comandos shell aprovados que tenham acesso ao mesmo UID. A proteção dos arquivos contra TOCTOU por shell malicioso não é garantida; não há isolamento de processos por projeto.

## Permissões

Os schemas disponíveis seguem o nível do agente. O executor repete a validação. Delegados recebem `min(nível herdado, nível do delegado)` e compartilham os contadores de execução. No nível 1 ou 2, escritas confinadas ao projeto usam a autorização de arquivos do agente sem confirmação por arquivo. O campo opcional `confirmWrites` (padrão `false`, incluindo perfis antigos) ativa confirmação a cada escrita. Um delegado não pode desativar uma confirmação exigida pela coordenadora: recebe a opção efetiva por cópia, sem alterar seu perfil salvo. O nível 0 permanece sem escrita. Execução shell, registro de ferramenta e chamadas MCP exigem uma autorização nova. Consultar catálogo MCP também pede consentimento antes da conexão. Quando há confirmação, ela cobre os argumentos exibidos. A configuração de escrita não concede permissão a terminal ou MCP.

Sem fallback de provedor, execução automática de snippets da resposta, root ou privilégios presumidos. O usuário pode executar ferramentas criadas no chat somente pelo nível 2 e confirmação do script exato. Arquivos, ferramentas e servidores MCP não podem modificar esses limites por texto.

## Contexto e continuidade

Busca lexical extrai até cinco trechos sobrepostos de arquivos textuais e informa caminho/posição. Isso é um primeiro RAG, sem índice vetorial. A janela omite turnos antigos inteiros; nunca separa chamadas de ferramentas dos resultados. Turnos muito grandes falham explicitamente. Conversas e histórias simples são respondidas no chat, sem obrigação de criar ou atualizar arquivos em cada mensagem. O pedido do usuário já autoriza produzir a resposta; perguntas ficam reservadas a informações essenciais e decisões relevantes. Em tarefas com arquivos, o plano e catálogo são atualizados conforme necessário; continuidade narrativa é usada quando o usuário pede persistência ou já trabalha a história como projeto. O catálogo ganha inventário automático. Sem compactação por LLM, estimador real de tokens ou garantia de adequação à janela de todo modelo.

## Contratos externos

Chat usa `POST <base>/chat/completions`, `stream:false`, `messages` e `tools`. Modelo deve aceitar esse contrato. A resposta é filtrada para `role`, `content` e `tool_calls`; nenhum campo de raciocínio do provedor é exibido ou persistido. Respostas de erro HTTP não têm o corpo revelado. Redirecionamentos HTTP não são seguidos com credenciais. HTTPS é padrão; HTTP só é aceito com localhost/IP privado validado.

MCP é um subconjunto da versão 2025-11-25, sem anunciar capacidades extras. Inicializa sessão, envia `notifications/initialized`, percorre `tools/list` e executa `tools/call`. Lê JSON e eventos SSE que entregam um resultado completo. Não implementa retomada/reconexão, OAuth, stdio, solicitações de servidor nem a revisão 2026-07-28. Descrições e schemas remotos são conteúdo externo; cada chamada exibe endereço/nome/argumentos para consentimento.
