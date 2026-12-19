# HazeTune

HazeTune é um efeito nativo de correção vocal monofônica para os inserts do Mixer e o Master. Cada instância tem estado de DSP próprio. O Haze incorpora o efeito pelo host CLAP. O código também gera módulos CLAP e VST3.

## Operação

- **Key**, **Scale** e o teclado definem as notas aceitas. Incluir uma nota fora da escala converte a seleção atual em **Custom**.
- **Retune Speed** define o tempo de convergência. **Flex-Tune** reduz a correção de desvios pequenos. **Humanize** desacelera a correção em notas sustentadas. **Natural Vibrato** retém parte da modulação rápida.
- **Formant** desloca o envelope espectral. **Preserve Formants** mantém a velocidade original dentro de cada grão quando o ajuste está em zero. Desativar a preservação vincula essa velocidade à razão de afinação.
- **Input Type** e **Minimum F0** limitam a busca de fundamental. **Tracking** define o limiar de aceitação. **Transpose** muda a afinação de saída, **Reference Pitch** define A4 e **Mix** combina o sinal processado com o sinal original compensado.
- **MIDI Target** usa a última nota ainda pressionada. **Nearest octave** usa sua classe cromática e **Exact note** usa a oitava tocada. No Haze, selecione um canal **MIDI Out**, defina a mesma **MIDI Port** no gerador e no HazeTune e envie notas pelo Piano Roll ou toque o gerador ao vivo. **MIDI Channel** permite filtrar um canal, com 0 para Omni. A exportação usa a rota interna.
- **Graph** desenha alvos absolutos na trajetória do transporte. Congele a vista para editar um trecho. Arraste com o botão direito para apagar. Use a roda para deslocar a vista no tempo e Shift + roda para mudar a faixa de notas. Shift ao desenhar produz valores fracionários. Entre as edições, valem as regras de Automatic ou MIDI. A grade usa intervalos de 20 ms e até 8192 células editadas por instância. A trajetória corrigida mostra a F0 estimada após o ajuste calculado pelo DSP.
- O seletor de presets oferece **Natural**, **Hard Lock** e **Lower Register**. Os parâmetros de som recebem automação. A persistência CLAP no projeto HZ inclui parâmetros, notas, rota MIDI e alvos gráficos.

## Processamento

O DSP combina os canais para estimar a fundamental. Usa autocorrelação normalizada em um sinal filtrado e subamostrado. A busca seleciona o primeiro pico periódico compatível com o melhor candidato e refina o período por interpolação parabólica. Os hops de análise são de 4 ms. Energia e periodicidade insuficientes afastam o sinal processado em favor do original. Ataques impulsivos também reduzem a contribuição processada.

A síntese usa sobreposição e soma de grãos sincronizados aos períodos estimados. O estéreo compartilha as posições de leitura. A distância entre os centros de síntese determina a afinação. A velocidade de leitura dentro do grão determina o ajuste espectral. As trajetórias, o desvio e os níveis passam ao editor por atômicos. O editor usa Canvas e os tokens do tema ativo.

Saltos grandes de período precisam persistir por três análises antes de mover a grade de síntese. Estimativas instáveis afastam o sinal processado. Quando a correção cruza zero, a grade continua ativa por até 60 ms para evitar trocas rápidas de fase entre os caminhos. O retorno ao sinal seco usa uma transição gradual. Resíduos automáticos de até 3 cents não iniciam uma nova grade de grãos. Transposição e alvos manuais mantêm o limiar de 0,5 cent.

O DSP e os eventos MIDI usam armazenamento reservado na ativação. O callback do efeito não aloca, adquire locks ou acessa o disco. A latência fixa de 35 ms é comunicada ao host e aplicada aos dois caminhos do Mix. São 1680 amostras a 48 kHz, antes dos buffers e conversores da interface de áudio. O efeito aceita mono ou estéreo e frequências de amostragem de 8 a 384 kHz.

## Importação do Pitcher

O importador usa o nome interno do slot e o estado lido pelo parser FLP. Reconhece o estado SSLF/1RTP de 160 bytes e a variante observada com quatro zeros adicionais. O slot passa a armazenar um HazeTune. O estado do Pitcher fica arquivado na instância, inclusive os campos sem conversão, até o limite de 64 KiB de dados de origem por slot. A importação dispensa as DLLs da Image-Line.

| Campo de origem | Conversão |
| --- | --- |
| Posição, ativação e intensidade do Mixer | Mantidas no mesmo slot, inclusive as automações de intensidade. |
| Correction Speed | Conversão normalizada para 0–400 ms. O índice FL 0 aponta para Retune Speed e os valores e formas da curva ficam no domínio original. A equivalência temporal entre algoritmos não foi calibrada. |
| Notas ativas | Os 12 bytes de seleção são preservados. O importador representa o padrão diatônico observado na demo como Major. Seleções manuais mantêm a máscara em Custom. |
| Bypass | O bypass global abre o Mix interno em zero. Bypass por nota preservado quando expresso em valores binários. |
| Formant e Fine Tune | Conversão do switch de preservação e do ajuste fino na faixa documentada de ±1 semitom. |
| MIDI e Octaves | Conversão dos modos monofônicos. Instâncias que usavam harmonização abrem em nota exata e registram a perda de vozes. |
| Referência e mínimo de F0 | Campos literais em Hz aceitos dentro da faixa suportada. A referência neutra usa 440 Hz. O mínimo codificado como 2 nas demos ficou sem conversão. |
| Outros | O log registra codificação da porta MIDI, gênero do formante, canal de referência, panorâmica de vozes e índices de automação sem equivalência verificada. Configure a porta nas instâncias importadas que usem MIDI. |

Os projetos **Pitcher.flp** e **Astes – Bien Duro.flp**, da instalação do FL Studio 2026, forneceram 1 e 11 instâncias para validar o parser. A automação de velocidade da demo alimenta dois inserts. Os dois clipes de intensidade conservam seus destinos. O roteamento MIDI interno cobre inserts diretos do Mixer. Contêineres Patcher e a compensação adicional dos efeitos anteriores ao insert ficam fora da rota de eventos MIDI.

Referências de formato e comportamento [File Formats](https://fileformats.org/audio/music-project/flp/plugin/image-line-pitcher/) e [manual do Pitcher](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Pitcher.htm).

## Medições de áudio

Na validação de ponta a ponta, o Haze em Release abriu um FLP de teste com um clipe vocal f1 do VocalSet e um estado de Pitcher. O log de `--render --builtin-only --rate 48000 --seconds 3` identificou o Lemon Sampler no canal 0 e o HazeTune no slot 1.0. O WAV teve 3,13 s e pico linear de 0,026. Essa execução verifica importação e processamento no host. As medições de precisão abaixo usam o DSP isolado.

- Em tons harmônicos desafinados de 35 a 39 cents, o erro máximo de F0 detectada foi de **0,09**, **0,69** e **1,44 cents** a 44,1, 48 e 96 kHz, respectivamente. O pico da saída convergiu para a nota-alvo na grade de medição de 1 cent.
- Um impulso seguido de ruído mediu **1680 amostras** de atraso a 48 kHz, zero hops tonais e erro zero frente ao original atrasado.
- Em uma vogal sintética transposta cinco semitons, a ressonância dominante de 720 Hz apareceu em **640,7 Hz** com preservação e **961,1 Hz** com preservação desligada. A medição escolhe o harmônico mais forte na grade de saída.
- Em dois registros reais de vogal /a/ do VocalSet, o erro mediano em Hard Lock caiu de **30,53 para 4,50 cents** e de **36,30 para 2,61 cents**. Os percentis 95 da saída foram **55,51** e **74,13 cents**. Essa cauda inclui transições próximas aos limites entre notas. A medição usa janelas periódicas válidas de 60 ms e autocorrelação independente na saída.
- Nessas gravações, o percentil 99,9 do degrau entre amostras em Hard Lock caiu de **0,068 para 0,067** e de **0,014 para 0,013** em amplitude linear. Com uma quinta acima, a primeira gravação passou de pico **0,469 para 0,229**. Transposições acentuadas podem alterar a dinâmica e a coloração. Os indicadores são medições de sinal.
- O DSP isolado processou um segundo das gravações de 48 kHz em **3,17–3,56 ms** em um Ryzen 7 8700F, com compilação otimizada. A medição exclui host, interface, disco e drivers.

Áudio de Julia Wilkins, Prem Seetharaman, Allison Wahl e Bryan Pardo (2018), *VocalSet: A Singing Voice Dataset*. Gravações f1 e m1, long-straight /a/, convertidas para mono de 48 kHz. [Corpus VocalSet](https://zenodo.org/records/1442513) · [cópias das amostras](https://github.com/mblackman/vocalset-vowel-voicebanks/tree/main/source/vocalset) · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

## Testes

### Continuidade e headroom

O primeiro grão agora preserva a fase do sinal de entrada. Antes, a busca por
cruzamentos de zero deslocava a fase do caminho corrigido em relação ao seco.
Com pequenas variações na estimativa de pitch, a troca entre os caminhos podia
produzir grandes saltos mesmo em uma nota afinada. O teste
`steady_in_tune_voice_does_not_chatter_between_dry_and_psola` compara a saída
com a entrada atrasada. O teste `overlap_add_preserves_headroom_and_delayed_bypass_at_all_rates`
verifica picos e bypass em sinais próximos e acima de 0 dBFS, sem limitar o sinal.

O teste `pitch_glides_across_zero_do_not_switch_between_out_of_phase_paths`
mede a curvatura entre amostras durante um glissando harmônico com Retune Speed
de 0 ms. A 48 kHz, a troca anterior entre caminhos atingiu **0,0448** de curvatura
máxima. Com a continuidade da grade, a medição foi **0,00623**. O teste
`bypass_after_pitch_shift_releases_without_a_click` cobre a saída da correção.
`isolated_pitch_estimates_do_not_move_the_grain_grid` verifica a rejeição de
saltos isolados e a aceitação de mudanças persistentes. Esses testes não avaliam
a reprodução completa no host ou a gravação de uma produção específica.

Para medir uma gravação autorizada, converta-a para PCM mono float32 a 48 kHz e
aponte `HAZE_TUNE_VOICE_F32` para o arquivo bruto. O teste é opcional e verifica
picos, bypass e aplicação da correção com a entrada de teste ajustada a 0,95.

```powershell
ffmpeg -i voice.wav -ac 1 -ar 48000 -f f32le voice.f32
$env:HAZE_TUNE_VOICE_F32 = (Resolve-Path voice.f32).Path
cargo test -p haze-tune --lib recorded_voice_preserves_headroom -- --ignored --nocapture
```

O teste automatizado não substitui a escuta de transições, consoantes e
transposições extremas em material vocal.

```powershell
cargo test -p haze-tune -- --nocapture
$env:HAZE_PITCHER_DEMOS = "C:/Program Files/Image-Line/FL Studio 2026/Data"
cargo test -p session --lib pitcher -- --include-ignored
cargo test -p session --lib lemon_midi_out::tests
cargo build --release -p haze
```
