# Lumna

Agente pessoal que roda dentro do app, no Android, no Windows e no Linux. Só o modelo vem por API. Conversas, memória, fichas e arquivos ficam no aparelho.

## O que esta versão faz

- Chat com streaming, usando Anthropic ou qualquer serviço compatível com OpenAI.
- Projetos com pasta, instruções, conversas, memória e fichas próprias.
- Perfis Chat, História e Código. Mudam a personalidade, o modelo e o esforço. Todos usam as mesmas ferramentas, então nenhum pede para trocar de modo.
- Memória do projeto (status, feito, pendente, onde paramos, instruções de trabalho), lida em toda tarefa e atualizada pela IA.
- Leitura e escrita de arquivos só dentro da pasta do projeto. A versão anterior de cada arquivo fica em `.lumna/historico`.
- Gasto por tarefa, projeto e mês. Perto do limite, a tarefa pausa e pergunta.
- Tempo máximo sem resposta, erro real na tela e retomada do último passo salvo.

### Quando a IA diz que fez e não fez

O app confere cada resposta contra o registro das ferramentas. Se ela diz que gravou e nada foi gravado, o texto é descartado e ela precisa fazer ou se corrigir. Se insistir, aparece um aviso. Se gravar arquivos sem atualizar a memória, o app cobra a atualização. Arquivos marcados com o alfinete acompanham toda tarefa e, se forem grandes demais, precisam ser lidos antes de qualquer escrita.

A conferência de frases é por palavras em português e pode errar para os dois lados. O registro de ações embaixo de cada resposta vem do app, não do modelo.

## Limites conhecidos

- No Android não há terminal nem execução de código. Os projetos ficam na área do app, com importar e exportar. Desinstalar apaga tudo.
- No Linux, sem GNOME Keyring ou KWallet, a chave de API vale só até fechar o app.
- O gasto é calculado pelos preços cadastrados. Quando o provedor não informa o consumo, ou a resposta cai no meio, o app estima.
- Subtarefas criadas pela IA, voz, imagem e sincronização ainda não existem. O motor já roda tarefas em paralelo e o banco já registra um diário de mudanças.

## Instalar

Os instaladores saem em Actions, na execução mais recente de "Testes e instaladores", em Artifacts.

| Sistema | Arquivo |
|---|---|
| Android 8 ou mais novo, arm64 | `.apk` |
| Windows | `.exe` |
| Debian, Ubuntu | `.deb` |
| Fedora | `.rpm` |
| Arch, x86_64 e arm64 | `PKGBUILD` e `.tar.gz` juntos na mesma pasta, depois `makepkg -si` |

Para o APK novo atualizar o anterior, ele precisa ter sempre a mesma assinatura. Crie uma chave com `keytool`, guarde uma cópia e cadastre nos segredos do repositório `ANDROID_KEYSTORE_B64` (o arquivo em base64) e `ANDROID_KEYSTORE_PASS`. Sem isso, o APK sai como `Lumna-teste` e exige desinstalar o anterior.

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
