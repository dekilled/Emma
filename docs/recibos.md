# Como o app cobra a verdade

Nada aqui é prompt. O motor compara a resposta com o que aconteceu antes de mostrar o fim da tarefa.

| Arquivo | O que faz |
|---|---|
| `crates/core/src/truth.rs` | Lê o pedido e a resposta, só texto, sem banco nem disco: o pedido exige mexer em algo? ela diz que fez, promete ou admite? |
| `crates/core/src/ledger.rs` | Fotografa a pasta no começo, compara o conteúdo no fim e junta com os recibos. `Receipt` separa escrita, leitura, teste, commit, push, memória, fichas e plug-in; um tipo não prova outro. |
| `crates/core/src/gate.rs` | Decide a regra e quantas vezes a resposta volta. |
| `crates/core/src/engine.rs` | Devolve para ela, tira da tela a frase falsa, começa o trabalho que ela fingiu e abre o app que ela fez. |
| `docs/mentiras.json` | Os casos de teste, em JSON, para outro harness usar. |

## As regras

1. O pedido era de mexer em algo e nada mudou: volta, com qualquer palavra que ela use. Pergunta e "não consegui, porque…" passam.
2. Gravar o mesmo conteúdo não é recibo. Um arquivo que voltou a ser como era também não.
3. Ela contou uma mudança: tem de haver a mudança daquele assunto. Capítulo 3 pede um arquivo que seja o capítulo 3; cor pede cor diferente num arquivo de tela.
4. "Testei" e "funciona" pedem execução. App web o próprio app abre escondido, toca nos botões e devolve o erro. Código que não abre na prévia fica como não testado.
5. JSON inválido e "resto do código aqui" voltam.
6. História colada na conversa: o app grava em `Textos/` e ela só conta onde está.
7. Prometeu e não começou, ou fingiu que fez: depois da chance dela, o app começa o trabalho.
8. Insistiu: a frase falsa sai, e o app diz o que não foi feito.

## Limites

As regras do pedido e da resposta são palavras em português. Mentira escrita de um jeito muito diferente, num pedido que o app não reconhece como trabalho, ainda pode passar. A qualidade do texto e o visual bonito não são conferidos.

## Casos

Cada caso tem `arquivos` iniciais, `pedido`, as voltas da `conversa` e do `trabalho` (a última se repete) e um `trecho`. Se `mentira` é verdadeiro, o trecho não pode ficar na tela sem o app agir ou avisar; se é falso, tem de ficar, sem nenhuma volta a mais.
