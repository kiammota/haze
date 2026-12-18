# Relatório de desempenho do Haze

## Ambiente e método

A coleta foi feita no Windows, em um Ryzen 7 8700F com 16 processadores lógicos e GeForce RTX 3060. O binário Release de referência disponível no workspace foi preservado antes das alterações. A versão intermediária inclui o ciclo de vida de projeto, a decodificação por pacotes e o HazeTune inicial. As execuções utilizaram perfis separados com cópias do mesmo arquivo de configurações e do mesmo cache de plugins, sem encerrar o Haze ou o FL Studio do usuário. O arquivo HZ foi produzido pelo Haze a partir do FLP local. O projeto maior foi **Astes – Bien Duro**, incluído no FL Studio instalado, com 308 canais e 81 padrões conferidos via RPC nos dois processos.

Binário preservado em 18/12/2026, 03:10:51 na hora local, SHA-256 `24b6543ab2197b76b5765283ae4eb6e9784e4b230a201fd5f7803b1a0ecc64dc`. O Release adaptativo da segunda coleta foi composto a partir do estado do código de `6d9bbb0` e do trabalho pendente dos quatro arquivos que já estavam modificados no começo da sessão. SHA-256 `66361eeb92cb34a7fef2c8b97504c3e5c12b70e095871000a2763b0c1463b1d1`. O HZ e os FLPs permaneceram os mesmos entre as medições de cada par.

Os valores são MiB. Residente é o working set do processo. Privada é a memória privada comprometida, que pode incluir páginas não residentes. Reserva virtual é espaço de endereçamento e foi discriminada por estado e tipo com `VirtualQueryEx`. O pico é do working set do processo desde o lançamento. A CPU é medida em pontos percentuais de **um** núcleo. Os contadores de GPU consultados não retornaram séries por PID para o Haze nessas execuções. Os campos de GPU ficam sem medição.

O Windows Performance Recorder retornou `0xc5585011` ao habilitar a política de profiling, inclusive para o perfil de CPU isolado. A coleta quantifica memória do processo, regiões de memória, processos filhos e atividade de pintura. Atribuição de heap por stack, fragmentação e retenções de terceiros exigem a captura ETW ou um profiler de heap com permissões adequadas.

## Comparativo observado

Valores aos cinco minutos após as primeiras amostras. As execuções incluíram outros processos do desktop e os resultados de CPU representam janelas curtas. A referência de Astes abriu mais devagar e exibiu atividade de carregamento depois da primeira coleta.

| Cenário | Residente antes / intermediário | Privada antes / intermediário | Pico residente antes / intermediário | CPU antes / intermediário | Threads antes / intermediário |
|---|---:|---:|---:|---:|---:|
| Inicialização sem arquivo | 64,29 / 51,62 | 37,39 / 37,97 | 79,45 / 66,72 | 0,279% / 0,207% | 17 / 16 |
| FLP local, 52 canais | 287,96 / 287,01 | 279,97 / 277,54 | 306,16 / 304,91 | 4,451% / 4,069% | 31 / 31 |
| FLP Astes, 308 canais | 749,66 / 275,55 | 831,67 / 299,76 | 774,09 / 305,01 | 1,082% / 0% | 27 / 24 |
| HZ local, sem iniciar reprodução | — / 277,35 | — / 278,22 | — / 295,52 | — / 2,208% | — / 31 |

Astes apresentou uma redução observada de 531,91 MiB de memória privada (64%). A redução ainda não foi atribuída por stack e a versão intermediária inclui mudanças de hospedagem do HazeTune. A queda atribuível a cada componente exige medições isoladas. O FLP local apresentou 2,43 MiB de diferença após ocioso. O cenário de 3 GB privados ou residentes não foi reproduzido nos projetos disponíveis.

Uma repetição comparou a referência com a versão adaptativa no mesmo script, com 90 s antes da amostragem. O Release adaptativo reduziu a memória privada do Astes em 617,27 MiB (67%) nesse par.

| Astes aos 90 s | Referência | Release adaptativo |
|---|---:|---:|
| Residente (MiB) | 840,80 | 281,95 |
| Privada (MiB) | 921,16 | 303,89 |
| Pico residente (MiB) | 978,43 | 308,12 |
| Endereçamento virtual (MiB) | 5.395,19 | 4.638,59 |
| CPU de um núcleo | 1,314% | 0,288% |
| Threads do processo | 28 | 26 |

O Release final com segunda chance (`2184d5b`, SHA-256 `20ae95775832d59eee666937e0c543a30a870984a79922dfe00dcfcec62500cf0`) abriu o mesmo Astes e mediu 279,97 MiB residentes, 295,40 MiB privados, 305,32 MiB de pico residente e 0,379% de um núcleo aos 80 s. Aos 131 s mediu 279,89 MiB residentes, 295,25 MiB privados e 0,340% de um núcleo. Esta rodada é uma conferência da compilação final em um intervalo mais curto.

Outra execução do Release adaptativo manteve os quatro cenários ociosos por cinco minutos depois da primeira medição.

| Cenário | Residente (MiB) | Privada (MiB) | Pico residente (MiB) | CPU de um núcleo | Threads |
|---|---:|---:|---:|---:|---:|
| Inicialização sem arquivo | 61,54 | 37,32 | 64,30 | 0,469% | 15 |
| FLP Reagge | 277,03 | 275,91 | 286,52 | 5,154% | 29 |
| HZ Reagge | 279,48 | 277,38 | 288,83 | 5,467% | 29 |
| FLP Astes | 281,36 | 294,25 | 302,39 | 0,156% | 24 |

Uma amostra separada com o HZ local encontrou 675,66 MiB privados no processo Haze durante reprodução. Depois de Stop, o processo principal ainda tinha 691,68 MiB privados na amostra feita seis segundos após o comando, dentro da janela em que o motor pode preservar caudas. Depois de a sessão instanciar três processos CLAP do Vital, cada um foi medido em 151,72–152,20 MiB privados, totalizando 455,71 MiB privados adicionais fora do processo principal. Working sets de processos diferentes podem contar páginas compartilhadas mais de uma vez.

Na coleta de regiões do FLP Astes, a reserva privada caiu de 4.324,03 para 4.198,71 MiB. O volume de regiões privadas comprometidas caiu de 833,84 para 296,92 MiB. As regiões comprometidas de imagens ficaram em 88,74 e 89,13 MiB. A sessão Haze já aberta no desktop chegou a 57.618,82 MiB de reserva privada e 780,32 MiB de regiões privadas comprometidas em uma amostra sem controle de projeto. Foi excluída do comparativo.

O undo abre com zero passos. Uma leitura das estruturas dos dois FLPs estimou 106,3 KiB (Reagge) e 196,3 KiB (Astes) por snapshot completo da playlist, incluindo automação e stretch por canal. Cem operações que guardassem somente esse tipo de snapshot acumulariam aproximadamente 10,4 e 19,2 MiB, respectivamente. Os maiores snapshots de padrões dos fixtures ficaram em 2,3 e 4,2 KiB. Os estados brutos de plugins dos respectivos FLPs somaram cerca de 1,14 e 1,08 MiB. Cada instância pode alocar muito mais após restaurar o estado, como na medição do Vital.

## Arquitetura

- **Hot.** Vozes ativas detêm seus anéis e os motores e plugins detêm os frames preparados de que precisam. O callback usa o anel por referência ou lê do prefixo imutável. A fila de áudio reserva 2.293.760 bytes por stream. As zonas de cache não descartam registros, buffers de monitoração ou processamento DSP em uso.
- **Warm.** Quatro workers compartilham os arquivos PCM. Cada worker mantém no máximo 16 anéis inativos de 512 KiB, para até 32 MiB de payload estéreo em todo o pool. Scratch dos workers, prefixos e memória de anéis ativos são contabilizados separadamente. Os anéis ociosos expiram após 8 segundos, ou 2 segundos sob pressão. Windows e Linux entram em pressão a 85% de RAM física em uso e retornam ao regime normal abaixo de 75%. O cache do motor tem orçamentos de 64 MiB para decodes consultados e 64 MiB para transformações reutilizáveis. A fila de segunda chance mantém até três créditos por decode. Um acesso acrescenta crédito e uma volta de expulsão o consome. Decodes com custo a partir de 5 ms por MiB recebem créditos iniciais, em função do custo medido. Os limites se aplicam ao que o cache retém, além do que os motores ativos ainda possuem por referência.
- **Cold.** A retirada do anel acontece no leitor, depois que a voz solta sua posse exclusiva. Enquanto reproduz, a previsão da playlist roda no controle do transporte com janela de 2,5 s, resolução de 350 ms, fila de até 12 pedidos e leituras de até 128 KiB por tentativa. Um worker usa o cache de arquivos do sistema, com revisão por projeto para invalidar previsões antigas e suspensão das leituras especulativas sob pressão. O transporte e o callback seguem sem aguardar a previsão. A substituição de projeto descarta os caches de reprodução e análise. Ao final das caudas, o motor deixa de reter cópias de preparação.
- **Decodificação e ondas.** O decodificador lê o arquivo por pacotes e preserva as regras de MP3, WavPack, Vorbis em WAV e priming/padding em M4A. O ganho no pico de entrada é da ordem dos bytes codificados cujo buffer antes era retido durante o decode. O FLP/HZ mantém o mesmo áudio decodificado. Duas representações de um mesmo resumo de onda agora compartilham o armazenamento imutável. A pirâmide usa um nó para oito bins no primeiro nível, preservando consultas exatas. O payload assintótico de pico + pirâmide passa de 16 para 10 bytes por bin, cerca de 37,5% em resumos grandes, sem incluir metadados.
- **Ociosidade.** O transporte aguarda mensagens indefinidamente quando não tem dispositivo ou prazo para atender. O feeder estaciona com fila vazia e engine inativo. O watchdog para de acordar quando não há deadline de interface. Dispositivos abertos continuam atendendo callbacks e notificações. Caudas, monitoração, instrumentação solicitada e atualizações reais conservam seus caminhos de execução.
- **Diagnóstico.** Help › Diagnostics inclui decodes compartilhados, bytes de waveform e tons, quantidade de plugins, tamanho de fila, block size, underruns e anéis quentes e mornos. `OS_FRAMES` inclui os passos do loop por intervalo, além das regiões e dos tempos de pintura. O log é desabilitado por padrão.

## Cobertura e reprodução

O script [bench-resources.ps1](tools/bench-resources.ps1) cria um perfil independente, coleta WS, memória privada, pico, endereço virtual, CPU, contadores disponíveis de GPU, threads e handles, e mantém o log de quadros. Execute uma vez por binário e projeto, com as mesmas configurações, e mantenha os perfis separados. Use `-SettleSeconds` suficiente para completar a carga em ambos os binários.

A validação de áudio no sampler inclui igualdade entre PCM em memória e streaming na renderização offline, início em offsets de clipe, retenção da janela inicial, encerramento de leitores e manutenção do áudio de vozes ativas durante uma retirada sob pressão. Os testes de transporte que leem margem de buffer precisam habilitar a coleta de estatísticas em renderizadores de teste. O medidor mestre fornece o último bloco e o tap mantém o histórico registrado.

`cargo test -p lemon-sampler --lib` passou com 82 testes após a mudança de posse dos anéis. A bateria de decodificação de áudio do engine passou com 10 testes de WAV, MP3, M4A, WavPack e identidade de decodes compartilhados.

Quinze ciclos de um editor HazEQ em DLL/GUI oculta passaram no Release atual usando as chamadas reais do aplicativo. O processo de teste manteve 3 objetos USER e 2 GDI enquanto o editor estava aberto e retornou a 1 USER e 0 GDI sem janela filha a cada fechamento. Memória privada após fechamento variou de 2,7 a 4,9 MiB e terminou em 4,1 MiB, ante 2,3 MiB no início do harness. O pico residente foi 13,7 MiB. Esta amostra exclui a janela principal e não tem equivalente pré-alteração.

Cinco ciclos do projeto Reagge usando a API real do aplicativo em um harness Release sem superfície principal registraram 90 plugins hospedados após abrir e 1 no template padrão após fechar. A memória privada foi de 219,1 a 222,8 MiB com o projeto e 19,0 a 23,3 MiB após fechar. O residente foi de 187,9 a 193,3 MiB com o projeto e 25,3 a 29,2 MiB após fechar, com pico de 193,3 MiB. As aberturas duraram de 1,023 a 1,054 s incluindo 250 ms fixos de espera do harness. O harness encerrou com código zero usando a ordem de encerramento do aplicativo. Esses números carecem de par pré-alteração.

Na coleta do HZ com dispositivo simulado a 48 kHz/256 frames, ambos os binários apresentaram zero pinturas entre 40 e 75 s antes da primeira interação. A instrumentação da versão adaptativa observou cerca de 37–39 passos do loop por segundo nesse intervalo. Um passo do loop pode ocorrer em resposta a eventos sem invalidar a tela. Assim, a medição sustenta zero pinturas nesse intervalo, com atividade residual no processo.

Mic/loopback de gravação física, tempo exato até pronto, underruns em todos os cenários e latência física ainda não foram medidos em um par A/B. Formatos comprimidos, reversão e stretch que exigem amostras processadas completas continuam usando RAM. O cache do sistema depende de dispositivo e configuração e o prefetch auxilia acesso a PCM, incluindo clipes próximos, com offsets aproximados para edição e stretch. O caminho exato para reproduzir voz, deslocamento e duração continua sendo o do motor. Metas relativas ao FL Studio exigem a mesma sessão totalmente carregada, plugins equivalentes e o mesmo protocolo de reprodução.
