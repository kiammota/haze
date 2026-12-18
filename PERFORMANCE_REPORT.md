# Relatório de desempenho do Haze

## Ambiente e método

A coleta foi feita no Windows, em um Ryzen 7 8700F com 16 processadores lógicos e GeForce RTX 3060. O binário Release de referência disponível no workspace foi preservado antes das alterações. A versão intermediária inclui o ciclo de vida de projeto, a decodificação por pacotes e o HazeTune inicial. As execuções utilizaram perfis separados com cópias do mesmo arquivo de configurações e do mesmo cache de plugins, sem encerrar o Haze ou o FL Studio do usuário. O arquivo HZ foi produzido pelo Haze a partir do FLP local. O projeto maior foi **Astes – Bien Duro**, incluído no FL Studio instalado, com 308 canais e 81 padrões conferidos via RPC nos dois processos.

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

Uma amostra separada com o HZ local encontrou 675,66 MiB privados no processo Haze durante reprodução. Depois de Stop, o processo principal ainda tinha 691,68 MiB privados na amostra feita seis segundos após o comando, dentro da janela em que o motor pode preservar caudas. Depois de a sessão instanciar três processos CLAP do Vital, cada um foi medido em 151,72–152,20 MiB privados, totalizando 455,71 MiB privados adicionais fora do processo principal. Working sets de processos diferentes podem contar páginas compartilhadas mais de uma vez.

Na coleta de regiões do FLP Astes, a reserva privada caiu de 4.324,03 para 4.198,71 MiB. O volume de regiões privadas comprometidas caiu de 833,84 para 296,92 MiB. As regiões comprometidas de imagens ficaram em 88,74 e 89,13 MiB. A sessão Haze já aberta no desktop chegou a 57.618,82 MiB de reserva privada e 780,32 MiB de regiões privadas comprometidas em uma amostra sem controle de projeto. Foi excluída do comparativo.

## Arquitetura

- **Hot.** Vozes ativas detêm seus anéis e os motores e plugins detêm os frames preparados de que precisam. O callback usa o anel por referência ou lê do prefixo imutável. A fila de áudio reserva 2.293.760 bytes por stream. As zonas de cache não descartam registros, buffers de monitoração ou processamento DSP em uso.
- **Warm.** Quatro workers compartilham os arquivos PCM. Cada worker mantém no máximo 16 anéis inativos de 512 KiB, para até 32 MiB de payload estéreo em todo o pool. Scratch dos workers, prefixos e memória de anéis ativos são contabilizados separadamente. Os anéis ociosos expiram após 8 segundos, ou 2 segundos sob pressão. Windows e Linux entram em pressão a 85% de RAM física em uso e retornam ao regime normal abaixo de 75%. O cache do motor tem orçamentos de 64 MiB para decodes consultados e 64 MiB para transformações reutilizáveis. Os limites se aplicam ao que o cache retém, além do que os motores ativos ainda possuem por referência.
- **Cold.** A retirada do anel acontece no leitor, depois que a voz solta sua posse exclusiva. Enquanto reproduz, a previsão da playlist roda no controle do transporte com janela de 2,5 s, resolução de 350 ms, fila de até 12 pedidos e leituras de até 128 KiB por tentativa. Um worker usa o cache de arquivos do sistema, com revisão por projeto para invalidar previsões antigas e suspensão das leituras especulativas sob pressão. O transporte e o callback seguem sem aguardar a previsão. A substituição de projeto descarta os caches de reprodução e análise. Ao final das caudas, o motor deixa de reter cópias de preparação.
- **Decodificação e ondas.** O decodificador lê o arquivo por pacotes e preserva as regras de MP3, WavPack, Vorbis em WAV e priming/padding em M4A. O ganho no pico de entrada é da ordem dos bytes codificados cujo buffer antes era retido durante o decode. O FLP/HZ mantém o mesmo áudio decodificado. Duas representações de um mesmo resumo de onda agora compartilham o armazenamento imutável. A pirâmide usa um nó para oito bins no primeiro nível, preservando consultas exatas. O payload assintótico de pico + pirâmide passa de 16 para 10 bytes por bin, cerca de 37,5% em resumos grandes, sem incluir metadados.
- **Ociosidade.** O transporte aguarda mensagens indefinidamente quando não tem dispositivo ou prazo para atender. O feeder estaciona com fila vazia e engine inativo. O watchdog para de acordar quando não há deadline de interface. Dispositivos abertos continuam atendendo callbacks e notificações. Caudas, monitoração, instrumentação solicitada e atualizações reais conservam seus caminhos de execução.
- **Diagnóstico.** Help › Diagnostics inclui decodes compartilhados, bytes de waveform e tons, quantidade de plugins, tamanho de fila, block size, underruns e anéis quentes e mornos. `OS_FRAMES` inclui os passos do loop por intervalo, além das regiões e dos tempos de pintura. O log é desabilitado por padrão.

## Cobertura e reprodução

O script [bench-resources.ps1](tools/bench-resources.ps1) cria um perfil independente, coleta WS, memória privada, pico, endereço virtual, CPU, contadores disponíveis de GPU, threads e handles, e mantém o log de quadros. Execute uma vez por binário e projeto, com as mesmas configurações, e mantenha os perfis separados. Use `-SettleSeconds` suficiente para completar a carga em ambos os binários.

A validação de áudio no sampler inclui igualdade entre PCM em memória e streaming na renderização offline, início em offsets de clipe, retenção da janela inicial, encerramento de leitores e manutenção do áudio de vozes ativas durante uma retirada sob pressão. Os testes de transporte que leem margem de buffer precisam habilitar a coleta de estatísticas em renderizadores de teste. O medidor mestre fornece o último bloco e o tap mantém o histórico registrado.

Mic/loopback de gravação física, alternância repetida de janelas de plugins, unload repetido do projeto pela interface, tempo exato até pronto, underruns em todos os cenários e latência física ainda não foram medidos em um par A/B. Formatos comprimidos, reversão e stretch que exigem amostras processadas completas continuam usando RAM. O cache do sistema depende de dispositivo e configuração e o prefetch auxilia acesso a PCM, incluindo clipes próximos, com offsets aproximados para edição e stretch. O caminho exato para reproduzir voz, deslocamento e duração continua sendo o do motor. Metas relativas ao FL Studio exigem a mesma sessão totalmente carregada, plugins equivalentes e o mesmo protocolo de reprodução.
