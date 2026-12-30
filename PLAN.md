# Perto — plano de execução

> **Comando para o agente** — Execute integralmente a seção MVP deste arquivo em `verseles/perto`, incluindo testes, documentação e automações. Use [o protótipo completo](docs/Perto.html) como referência visual. Entregue código funcional e evidências de verificação. Pare antes da fase 2.

## Contrato de execução

- Inspecione o checkout, a branch padrão, o README, eventuais instruções do projeto e os arquivos já presentes. Preserve o trabalho existente. Comece do estado real do repositório. Não dependa de mensagens anteriores, de pastas locais do autor ou de arquivos fora do Git.
- O objetivo final é bloquear e reabrir a sessão por proximidade Bluetooth em Windows, macOS e Linux, sem instalar nada ou mudar configurações no celular ou relógio. Um aparelho só é elegível se o computador já puder reconhecê-lo de forma estável.
- Use Rust e [Rune da Anomaly](https://github.com/anomalyco/rune) para a interface nativa. O HTML é uma referência visual e comportamental, não será carregado pelo aplicativo. Este plano prevalece em caso de divergência, inclusive na ordem dos modos de retorno.
- Implemente em branch própria, com commits pequenos. Se houver acesso de escrita, envie a branch, abra um PR e acompanhe os checks. Corrija falhas reproduzíveis. Se faltar acesso, entregue commits locais e comandos exatos para continuar. Não crie tags reais, publique releases, altere permissões ou faça merge durante a implementação inicial.
- Não instale provedores de login, altere políticas de autenticação, desative controles do sistema ou bloqueie a máquina do desenvolvedor durante testes automatizados. Não configure hardware real sem ação explícita do usuário. Trabalhe em simulação por padrão.
- Diante de um bloqueio técnico, conclua as tarefas independentes e documente precisamente a lacuna. Não apresente um mock como integração pronta.

## MVP — v0.1

**Entrega mínima útil:** testar a política de saída e retorno nos três desktops e, em um Windows compatível, permitir que o usuário habilite o bloqueio real ao se afastar. O retorno real continua com a autenticação normal do sistema.

| Capacidade | Windows x64 | macOS Apple Silicon | Linux x64 |
|---|---|---|---|
| Janela Rune, preferências e simulador | Sim | Sim | Sim |
| Leitura BLE e bloqueio local opt-in | Sim | Fase 2 | Fase 2 |
| Desbloqueio por proximidade | Simulado | Simulado | Simulado |
| Pacote portátil de demonstração | ZIP | .app em ZIP | tar.gz |

As arquiteturas da tabela são o recorte inicial. Identifique as limitações no README, nas notas da versão e na interface. Não apresente os três binários como equivalentes em integração nativa.

### 1. Projeto e arquitetura

- [ ] Inicialize o projeto Cargo e versione `Cargo.lock`. Use a dependência Git `rune` com revisão exata de `dev`. Referência consultada: `30b96828954d5882cab73bfe4aecc83af979a3a8`, Rust 1.99.1, edição 2024. Valide disponibilidade e compatibilidade antes de fixar. Se necessário, registre o motivo de qualquer troca. Consulte `examples/hello`, `examples/settings` e `crates/rune/README.md` na mesma revisão.
- [ ] Prefira um pacote com módulos pequenos. Separe política pura, relógio, fonte de sinais, integração de sessão, persistência e telas. Evite um serviço privilegiado. Isole as dependências Windows com `cfg`. O núcleo deve ser testável sem janela, rádio ou permissões.
- [ ] Use eventos tipados e relógio injetável. A UI renderiza o estado e dispara ações. Processamento de sinal e operações de sistema ficam fora do ciclo de pintura. A tela de teste usa instâncias isoladas e nunca recebe o adaptador real de bloqueio.
- [ ] Salve preferências versionadas no diretório de configuração do usuário, com escrita atômica. Valide limites e valores na leitura. Arquivo inválido, aparelho alterado ou estado desconhecido desativam as ações reais até nova confirmação. Nunca persista uma autorização de desbloqueio.

### 2. Interface mínima

- [ ] Abra `docs/Perto.html` localmente e navegue por **Primeiro uso**, **Dispositivos**, **Proximidade**, **Regras**, **Testar regras**, **Atividade** e **Opções**. Preserve a identidade Perto, a hierarquia visual, o destaque índigo, o português brasileiro e as ilustrações. O relógio e o celular estão nas funções `watchDrawing()` e `phoneDrawing()`. Extraia os SVGs expandidos e válidos durante o desenvolvimento, sem executar JavaScript em produção. Mantenha o HTML original intacto.
- [ ] Reduza a navegação a três telas. **Início** apresenta aparelho, RSSI, estado, pausa, último evento e acesso ao teste. **Configuração** reúne escolha de um dispositivo, calibração e regras. **Teste** oferece eventos simulados, passagem do tempo e histórico em memória com o motivo de cada decisão.
- [ ] No primeiro uso, abra a configuração com orientação curta. Distinga visualmente “Simulação”, “Somente leitura”, “Bloqueio ativo” e “Indisponível”. Permita trocar de aparelho e refazer a calibração. Dados fictícios só aparecem em simulação.
- [ ] Use tema do sistema, foco visível, rótulos acessíveis, navegação por teclado e rolagem em janelas pequenas. Minimizando a janela, o monitoramento habilitado continua. Ao encerrar o processo, ele para. Informe esse comportamento.
- [ ] Na configuração de retorno, mostre as opções abaixo na ordem indicada. No MVP, identifique o grupo como **Retorno simulado**. Não crie controles ativos que prometam desbloqueio real.

| Ordem | Modo | Comportamento na volta |
|---|---|---|
| 1 | **Tecla específica** | Selecione inicialmente esta opção. Permita escolher e trocar uma tecla. Só um novo pressionamento da tecla escolhida depois da confirmação de proximidade vale. |
| 2 | **Qualquer tecla** | Exija um novo pressionamento após a confirmação. |
| 3 | **Automaticamente** | Reabra a sessão simulada após confirmar o sinal. |
| 4 | **Somente senha** | Nunca reabra por Bluetooth. |

A tecla evita ativações acidentais. Ela não comprova identidade. Ignore teclas já mantidas pressionadas, repetição automática e eventos anteriores à volta. Use somente eventos da janela de teste em foco, sem capturar teclas globais. Se não houver tecla válida escolhida, exija a senha simulada. Nunca solicite uma senha real, use o botão “Simular autenticação por senha”.

### 3. Política de proximidade e expiração

- [ ] Modele explicitamente sessão aberta, aguardando saída, bloqueada por afastamento, confirmando retorno, aguardando tecla e senha obrigatória. Registre um motivo legível para cada transição. Uma ordem de bloqueio pendente não equivale a bloqueio confirmado.
- [ ] Use a mediana de uma janela curta de leituras recentes, com limites distintos para saída e entrada. Descarte eventos atrasados ou de outra referência. Expire leituras antigas. Meça perto da mesa e fora dela. Se as amostras se sobrepuserem demais, sinalize baixa confiança e peça nova medição antes de habilitar o bloqueio real. Não converta RSSI em metros.
- [ ] Valores iniciais editáveis para a demonstração: saída em −72 dBm ou menos por 10 s, retorno em −58 dBm ou mais por 3 s. Mantenha pelo menos 6 dB de separação. Na faixa intermediária preserve o estado estável e interrompa contagens que exijam sinal contínuo. Mostre os valores ao usuário.
- [ ] Só permita o retorno Bluetooth simulado após um afastamento confirmado que tenha causado o bloqueio pelo Perto. A volta exige amostras novas. Se o sinal deixar de qualificar enquanto aguarda tecla, descarte a autorização pendente.
- [ ] **Validade absoluta de N horas** desde a última autenticação bem-sucedida por senha. Valor inicial de 8 h, editável em horas positivas. Ao atingir ou ultrapassar N, proíba o próximo desbloqueio por Bluetooth, inclusive se já aguardava tecla. Não interrompa uma sessão aberta só por esse vencimento. Retornos Bluetooth, teclas, pausas e reinícios nunca renovam a validade. Só a senha poderá renová-la. Reduzir N tem efeito imediato. Aumentar N não recupera uma autorização já expirada.
- [ ] **Ausência prolongada** é outro limite, inicialmente 30 min configuráveis desde a saída. Quando qualquer limite vencer, prevalece a senha. Considere o tempo em suspensão e nunca prolongue a autorização por ajuste do relógio. Se não for possível determinar tempo ou método de autenticação com segurança, exija nova autenticação.
- [ ] Primeiro login após inicialização, logout, hibernação, bloqueio manual, bloqueio externo por inatividade, reinício do monitor e troca de dispositivo exigem senha no simulador. Após suspensão, exigir senha por padrão, com opção de configuração. Mantenha intactos os mecanismos de acesso e recuperação do sistema real.
- [ ] Perda total de sinal com monitoramento armado leva a uma tentativa única de bloqueio após a tolerância de saída, com retorno condicionado à autenticação normal. Diferencie ausência do aparelho de falha do adaptador. Sem permissão, sem rádio ou com erro de leitura, indique a falha, invalide o retorno e evite ciclos de bloqueio. Pausa cancela contagens e impede novas ações automáticas.

### 4. Única integração real do MVP

- [ ] Em Windows, use APIs documentadas de Bluetooth LE para enumerar dispositivos já observáveis e coletar RSSI. Exiba limitações de descoberta, privacidade de endereços e compatibilidade. Não use apenas o nome anunciado para identificar o dispositivo. Sem uma referência estável, ofereça apenas o simulador.
- [ ] Comece em leitura, demonstre as decisões previstas e exija adesão explícita para armar. Exija presença inicial estável antes da primeira saída. Após autenticação manual longe do aparelho, não bloqueie novamente até registrar nova presença e saída.
- [ ] Solicite o bloqueio da sessão interativa com [LockWorkStation](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-lockworkstation). Confirme o resultado por notificações da sessão. Trate negação, erro e ausência de confirmação. Não repita chamadas indefinidamente.
- [ ] Não implemente desbloqueio real nesta versão. Não armazene, injete ou reproduza senhas, não simule digitação no login, não intervenha na criptografia do disco, no UAC ou em elevação administrativa. Bluetooth, identificador, RSSI e tecla não são prova suficiente de identidade.

### 5. GitHub Actions — parte obrigatória da primeira entrega

Crie **três workflows independentes**, acionáveis manualmente e com nomes de checks estáveis. Nenhum depende do término de outro via `workflow_run`. Compartilhe comandos ou ações compostas locais para evitar divergência. O repositório deve funcionar em um runner limpo.

| Arquivo em `.github/workflows/` | Gatilhos | Responsabilidade |
|---|---|---|
| `quality.yml` | PR, push na branch padrão, manual | Formatação, Clippy com warnings como erro, validação de workflows e dependências. |
| `tests.yml` | PR, push na branch padrão, manual | Testes unitários, integração com fakes, smoke test Rune e compilação nas três plataformas. |
| `release.yml` | Tags SemVer `vX.Y.Z` e pré-versões, manual | Validar a versão, testar, compilar, empacotar em paralelo e publicar somente a partir da tag válida. Manual sem tag gera apenas artefatos de teste. |

- [ ] Defina uma matriz por sistema e arquitetura com runners nativos compatíveis. Use `strategy.fail-fast: false`. Não serialize por SO, não limite a concorrência a um e não encadeie Windows → macOS → Linux. Um erro em uma plataforma não cancela as demais. Confira dependências nativas, incluindo as do Linux, na revisão do Rune.
- [ ] No release, faça uma validação curta de tag, versão do Cargo e commit. Depois inicie **as três produções de pacote em paralelo**, cada qual com verificações próprias no mesmo SHA, build `--release --locked`, smoke test, empacotamento, checksum SHA-256 e upload de artefato com nome único. Não dependa de artefatos de PR nem do sucesso histórico de um workflow diferente.
- [ ] Exemplo de nomes: `perto-v0.1.0-windows-x86_64.zip`, `perto-v0.1.0-macos-aarch64.zip`, `perto-v0.1.0-linux-x86_64.tar.gz`. Inclua instruções, versão, arquitetura, limitações e licenças aplicáveis. Teste o executável extraído. Para smoke headless, use binário debug ou habilite tooling explicitamente no build de teste.
- [ ] Um único job final de publicação reúne os pacotes bem-sucedidos, verifica nomes, integridade e conjunto completo, monta `SHA256SUMS` e publica **um GitHub Release por tag**, com notas e indicação de pré-versão quando cabível. O ponto único de publicação evita disputa pela mesma tag. Se algum pacote falhar, retenha os demais em Actions, sem publicar uma versão incompleta. Permita reexecutar os jobs com falha sem duplicar releases ou sobrescrever silenciosamente versões publicadas.
- [ ] Agrupe concorrência por workflow e PR ou tag. Cancele execuções obsoletas de PR, nunca um release em andamento. Use permissões mínimas, leitura por padrão, `contents: write` apenas para publicar. Fixe ações externas por SHA verificado, limite tempo e separe caches por SO, arquitetura, toolchain e lockfile. Não passe segredos a código de PR. Não invente certificados. Documente claramente binários sem assinatura ou notarização.
- [ ] Execute um ensaio sem publicação dos pacotes, quando permitido pelo GitHub. Valide a matriz e anexe links dos runs disponíveis. O agente pode testar a lógica de empacotamento no PR sem dar permissão de publicação. Referência: [matrizes e controle de falhas](https://docs.github.com/en/actions/how-tos/write-workflows/choose-what-workflows-do/run-job-variations).

### 6. Critérios de aceite e entrega

- [ ] Cubra com testes determinísticos os limites exatos e instantes imediatamente anteriores, oscilação, leitura obsoleta, ausência inicial, rádio indisponível, saída interrompida, uma única solicitação por saída, falha de confirmação, troca de referência e pausa.
- [ ] Teste os quatro modos, tecla errada, tecla mantida desde antes da volta, perda de proximidade antes da tecla, bloqueio manual, retorno sem saída, expiração enquanto aguarda tecla, N horas sem renovação por Bluetooth, ausência de 30 min, suspensão, retrocesso do relógio e renovação unicamente pela autenticação por senha.
- [ ] Inclua testes de persistência e migração de configuração inválida. Demonstre que nenhum evento do simulador chega ao adaptador real. CI não depende de rádio físico, sessão privilegiada ou senha.
- [ ] Use o Runtime do Rune para acionar os controles e verificar mudanças de estado. Registre cenas de início, regras e teste. Gere PNGs e árvores headless em claro e escuro, ao menos em 1024×720 e no tamanho mínimo da janela. Inspecione corte, contraste, foco e navegação. Guarde diagnósticos como artefatos de Actions.
- [ ] Execute `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, `cargo test --locked --workspace` e `cargo build --locked --release`. Verifique também `cargo run --locked -- --scene inicio --snap target/inicio.png --settle` e `cargo run --locked -- --scene regras --tree target/regras.json`. Adapte somente se a revisão documentada exigir.
- [ ] Atualize o README em inglês com estado real do produto, matriz de suporte, screenshots nativos, instalação, execução, calibração, risco de falsificação e retransmissão, recuperação por senha, testes e processo de release. Inclua um roteiro manual de validação no Windows com hardware real, iniciado em modo de observação. Marque como pendente o que não pôde ser exercitado.
- [ ] Ao encerrar, informe branch, commits, PR, checks, artefatos, comandos executados e limitações. Não declare o MVP concluído se um item obrigatório estiver pendente. Encerre aqui a execução inicial.

---

## Próximas etapas — fora do MVP

### Fase 2 · v0.2 — paridade de bloqueio

1. Implementar leitura BLE e bloqueio nativos no macOS e Linux. Investigar CoreBluetooth e opções públicas de sessão no macOS. No Linux, validar BlueZ, logind e o bloqueador real em GNOME e KDE, incluindo Wayland. Quando indisponível, limitar as capacidades e explicar o motivo.
2. Verificar identidade estável, latência, consumo em repouso e sinais com relógios e celulares reais, sem alterar o aparelho. Medir falsos bloqueios e retomadas indevidas em ambientes com paredes e interferência.
3. Adicionar bandeja, inicialização opcional após login, histórico local com retenção configurável, notificações, calibração guiada completa e controles de acessibilidade. Desligar coleta de histórico por opção. Sem telemetria por padrão.

### Fase 3 · viabilidade de desbloqueio seguro

1. Fazer provas de conceito separadas para cada SO, em ambiente descartável. Investigar provedores de credenciais do Windows, serviços públicos de autenticação do macOS e integração PAM com cada bloqueador Linux. Não presumir que a existência dessas APIs permita reabrir uma sessão com Bluetooth.
2. Confirmar se é possível provar uma autenticação anterior por senha, distinguir causas do bloqueio, obter presença autenticada de um aparelho já suportado e tratar a tecla no contexto autorizado pelo SO. Avaliar falsificação, replay, retransmissão, aparelho esquecido, operador indevido no teclado e abuso do canal local.
3. Autorizar apenas a sessão e usuário originais, com validade limitada, revogação e recuperação nativa. Não substituir login inicial ou mecanismos de elevação. Se uma plataforma exigir guardar senha, enfraquecer proteções ou configurar o aparelho remoto, manter somente bloqueio nela. Documentar a decisão e os riscos residuais antes de liberar qualquer modo real.

### Fase 4 · distribuição estável

Ampliar arquiteturas, empacotar instaladores, integrar assinatura e notarização quando houver credenciais apropriadas, atestar procedência e testar atualização, rollback e desinstalação limpa. Manter a matriz de release paralela e a publicação coordenada. Só anunciar desbloqueio nas combinações de sistema e dispositivo que passarem pelos testes de segurança e recuperação.
