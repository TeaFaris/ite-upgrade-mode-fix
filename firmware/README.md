# keyboard controller firmware

[по-русски ниже](#по-русски)

two kinds of files here:

- **`asus/`**: official ASUS keyboard firmware, taken unchanged out of the ASUS "ROG Keyboard Firmware Update" packages (ROGNkeyFWupdate V3.8.3.007 and V4.8.3.003, ASUS support pages, Firmware section). 47 Strix models. plus `asus/GA503*`: official firmware for 9 Zephyrus G15 GA503 models, plain chip images out of the folder the ASUS tool unpacks to `%TEMP%`, shared in [#2](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/2) (all checksums OK, bootloader byte for byte the one on GA401QC and GU603ZW chips, one of them already fixed a GA401QC in [#6](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/6)). the official updater only runs on Windows, with these files itefix can do the same from Linux
- **everything else**: dumps from real laptops, for models where ASUS doesn't publish the keyboard firmware (my GU605)

you don't have to pick anything by hand. `sudo itefix fix` (Windows: `itefix fix`) reads your chip, and only if your own firmware is broken it downloads a file from here: same model, same version branch (the first digit: .009 and .409 of the same model are two branches, most likely two keyboard variants, never mixed), and the bootloader of the file has to match the bootloader on your chip byte for byte, newest version first. it repairs every broken copy on your chip it has a clean copy for, so a file is useful even if only one of its copies is clean. ASUS changed the bootloader between some versions (the 2025 Strix .214 and .317 have different ones), that's why older versions are kept too.

<!-- index:start -->
| model | firmware | file | source | app A | app B |
|---|---|---|---|---|---|
| G614FM | .214 | [FGA00000.G614FM.214](asus/G614FM/FGA00000.G614FM.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G614FM | .317 | [FGA00000.G614FM.317](asus/G614FM/FGA00000.G614FM.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G614FP | .214 | [FGA00000.G614FP.214](asus/G614FP/FGA00000.G614FP.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G614FP | .317 | [FGA00000.G614FP.317](asus/G614FP/FGA00000.G614FP.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G614FR | .214 | [FGA00000.G614FR.214](asus/G614FR/FGA00000.G614FR.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G614FR | .317 | [FGA00000.G614FR.317](asus/G614FR/FGA00000.G614FR.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G614JI | .206 | [FGA00000.G614JI.206](asus/G614JI/FGA00000.G614JI.206) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G614JI | .315 | [FGA00000.G614JI.315](asus/G614JI/FGA00000.G614JI.315) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G614JJ | .206 | [FGA00000.G614JJ.206](asus/G614JJ/FGA00000.G614JJ.206) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G614JU | .206 | [FGA00000.G614JU.206](asus/G614JU/FGA00000.G614JU.206) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G614JU | .315 | [FGA00000.G614JU.315](asus/G614JU/FGA00000.G614JU.315) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G614JV | .206 | [FGA00000.G614JV.206](asus/G614JV/FGA00000.G614JV.206) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G614JV | .315 | [FGA00000.G614JV.315](asus/G614JV/FGA00000.G614JV.315) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G614JZ | .206 | [FGA00000.G614JZ.206](asus/G614JZ/FGA00000.G614JZ.206) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G614JZ | .315 | [FGA00000.G614JZ.315](asus/G614JZ/FGA00000.G614JZ.315) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G614PM | .214 | [FGA00000.G614PM.214](asus/G614PM/FGA00000.G614PM.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G614PM | .317 | [FGA00000.G614PM.317](asus/G614PM/FGA00000.G614PM.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G614PP | .214 | [FGA00000.G614PP.214](asus/G614PP/FGA00000.G614PP.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G614PP | .317 | [FGA00000.G614PP.317](asus/G614PP/FGA00000.G614PP.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G614PR | .214 | [FGA00000.G614PR.214](asus/G614PR/FGA00000.G614PR.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G614PR | .317 | [FGA00000.G614PR.317](asus/G614PR/FGA00000.G614PR.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G615JM | .214 | [FGA00000.G615JM.214](asus/G615JM/FGA00000.G615JM.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G615JM | .317 | [FGA00000.G615JM.317](asus/G615JM/FGA00000.G615JM.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G615JMR | .214 | [FGA00000.G615JMR.214](asus/G615JMR/FGA00000.G615JMR.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G615JMR | .317 | [FGA00000.G615JMR.317](asus/G615JMR/FGA00000.G615JMR.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G615JPR | .214 | [FGA00000.G615JPR.214](asus/G615JPR/FGA00000.G615JPR.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G615JPR | .317 | [FGA00000.G615JPR.317](asus/G615JPR/FGA00000.G615JPR.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G615LM | .214 | [FGA00000.G615LM.214](asus/G615LM/FGA00000.G615LM.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G615LM | .317 | [FGA00000.G615LM.317](asus/G615LM/FGA00000.G615LM.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G615LP | .214 | [FGA00000.G615LP.214](asus/G615LP/FGA00000.G615LP.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G615LP | .317 | [FGA00000.G615LP.317](asus/G615LP/FGA00000.G615LP.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G615LR | .214 | [FGA00000.G615LR.214](asus/G615LR/FGA00000.G615LR.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G615LR | .317 | [FGA00000.G615LR.317](asus/G615LR/FGA00000.G615LR.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G615LW | .214 | [FGA00000.G615LW.214](asus/G615LW/FGA00000.G615LW.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G615LW | .317 | [FGA00000.G615LW.317](asus/G615LW/FGA00000.G615LW.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G634JY | .315 | [FGA00000.G634JY.315](asus/G634JY/FGA00000.G634JY.315) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G634JZ | .315 | [FGA00000.G634JZ.315](asus/G634JZ/FGA00000.G634JZ.315) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G635LR | .317 | [FGA00000.G635LR.317](asus/G635LR/FGA00000.G635LR.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G635LW | .317 | [FGA00000.G635LW.317](asus/G635LW/FGA00000.G635LW.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G635LX | .317 | [FGA00000.G635LX.317](asus/G635LX/FGA00000.G635LX.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G713PI | .206 | [FGA00000.G713PI.206](asus/G713PI/FGA00000.G713PI.206) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G713PI | .315 | [FGA00000.G713PI.315](asus/G713PI/FGA00000.G713PI.315) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G713PU | .206 | [FGA00000.G713PU.206](asus/G713PU/FGA00000.G713PU.206) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G713PU | .315 | [FGA00000.G713PU.315](asus/G713PU/FGA00000.G713PU.315) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G713PV | .206 | [FGA00000.G713PV.206](asus/G713PV/FGA00000.G713PV.206) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G713PV | .315 | [FGA00000.G713PV.315](asus/G713PV/FGA00000.G713PV.315) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G733PY | .315 | [FGA00000.G733PY.315](asus/G733PY/FGA00000.G733PY.315) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G733PZ | .315 | [FGA00000.G733PZ.315](asus/G733PZ/FGA00000.G733PZ.315) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G814FM | .214 | [FGA00000.G814FM.214](asus/G814FM/FGA00000.G814FM.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G814FM | .317 | [FGA00000.G814FM.317](asus/G814FM/FGA00000.G814FM.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G814FP | .214 | [FGA00000.G814FP.214](asus/G814FP/FGA00000.G814FP.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G814FP | .317 | [FGA00000.G814FP.317](asus/G814FP/FGA00000.G814FP.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G814JI | .206 | [FGA00000.G814JI.206](asus/G814JI/FGA00000.G814JI.206) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G814JI | .315 | [FGA00000.G814JI.315](asus/G814JI/FGA00000.G814JI.315) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G814JU | .206 | [FGA00000.G814JU.206](asus/G814JU/FGA00000.G814JU.206) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G814JU | .315 | [FGA00000.G814JU.315](asus/G814JU/FGA00000.G814JU.315) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G814JV | .206 | [FGA00000.G814JV.206](asus/G814JV/FGA00000.G814JV.206) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G814JV | .315 | [FGA00000.G814JV.315](asus/G814JV/FGA00000.G814JV.315) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G814JZ | .206 | [FGA00000.G814JZ.206](asus/G814JZ/FGA00000.G814JZ.206) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G814JZ | .315 | [FGA00000.G814JZ.315](asus/G814JZ/FGA00000.G814JZ.315) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G814PM | .214 | [FGA00000.G814PM.214](asus/G814PM/FGA00000.G814PM.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G814PM | .317 | [FGA00000.G814PM.317](asus/G814PM/FGA00000.G814PM.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G814PP | .214 | [FGA00000.G814PP.214](asus/G814PP/FGA00000.G814PP.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G814PP | .317 | [FGA00000.G814PP.317](asus/G814PP/FGA00000.G814PP.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G815JMR | .214 | [FGA00000.G815JMR.214](asus/G815JMR/FGA00000.G815JMR.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G815JMR | .317 | [FGA00000.G815JMR.317](asus/G815JMR/FGA00000.G815JMR.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G815JPR | .214 | [FGA00000.G815JPR.214](asus/G815JPR/FGA00000.G815JPR.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G815JPR | .317 | [FGA00000.G815JPR.317](asus/G815JPR/FGA00000.G815JPR.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G815LM | .214 | [FGA00000.G815LM.214](asus/G815LM/FGA00000.G815LM.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G815LM | .317 | [FGA00000.G815LM.317](asus/G815LM/FGA00000.G815LM.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G815LP | .214 | [FGA00000.G815LP.214](asus/G815LP/FGA00000.G815LP.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G815LP | .317 | [FGA00000.G815LP.317](asus/G815LP/FGA00000.G815LP.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G815LR | .214 | [FGA00000.G815LR.214](asus/G815LR/FGA00000.G815LR.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G815LR | .317 | [FGA00000.G815LR.317](asus/G815LR/FGA00000.G815LR.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G815LW | .214 | [FGA00000.G815LW.214](asus/G815LW/FGA00000.G815LW.214) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G815LW | .317 | [FGA00000.G815LW.317](asus/G815LW/FGA00000.G815LW.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G834JY | .315 | [FGA00000.G834JY.315](asus/G834JY/FGA00000.G834JY.315) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G834JZ | .315 | [FGA00000.G834JZ.315](asus/G834JZ/FGA00000.G834JZ.315) | ASUS ROGNkeyFWupdate V3.8.3.007 | OK | OK |
| G835LR | .317 | [FGA00000.G835LR.317](asus/G835LR/FGA00000.G835LR.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G835LW | .317 | [FGA00000.G835LW.317](asus/G835LW/FGA00000.G835LW.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| G835LX | .317 | [FGA00000.G835LX.317](asus/G835LX/FGA00000.G835LX.317) | ASUS ROGNkeyFWupdate V4.8.3.003 | OK | OK |
| GA401QM | .005 | [FGA01200.GA401QM.005.bin](GA401QM/FGA01200.GA401QM.005.bin) | dump from a real laptop (#16), one leaked bit in app A fixed, booted | OK | blank |
| GA402XZ | .019 | [FGA00000.GA402XZ.019.bin](GA402XZ/FGA00000.GA402XZ.019.bin) | dump from a real laptop (#9, #12), one leaked bit in app B fixed, booted | BAD | OK |
| GA503IC | .009 | [FGA01200.GA503IC.009.bin](asus/GA503IC/FGA01200.GA503IC.009.bin) | ASUS ROG keyboard tool, shared in issue #2 | OK | blank |
| GA503IC | .409 | [FGA01200.GA503IC.409.bin](asus/GA503IC/FGA01200.GA503IC.409.bin) | ASUS ROG keyboard tool, shared in issue #2 | OK | blank |
| GA503IE | .009 | [FGA01200.GA503IE.009.bin](asus/GA503IE/FGA01200.GA503IE.009.bin) | ASUS ROG keyboard tool, shared in issue #2 | OK | blank |
| GA503IE | .409 | [FGA01200.GA503IE.409.bin](asus/GA503IE/FGA01200.GA503IE.409.bin) | ASUS ROG keyboard tool, shared in issue #2 | OK | blank |
| GA503IH | .009 | [FGA01200.GA503IH.009.bin](asus/GA503IH/FGA01200.GA503IH.009.bin) | ASUS ROG keyboard tool, shared in issue #2 | OK | blank |
| GA503IH | .409 | [FGA01200.GA503IH.409.bin](asus/GA503IH/FGA01200.GA503IH.409.bin) | ASUS ROG keyboard tool, shared in issue #2 | OK | blank |
| GA503IM | .009 | [FGA01200.GA503IM.009.bin](asus/GA503IM/FGA01200.GA503IM.009.bin) | ASUS ROG keyboard tool, shared in issue #2 | OK | blank |
| GA503IM | .409 | [FGA01200.GA503IM.409.bin](asus/GA503IM/FGA01200.GA503IM.409.bin) | ASUS ROG keyboard tool, shared in issue #2 | OK | blank |
| GA503QC | .009 | [FGA01200.GA503QC.009.bin](asus/GA503QC/FGA01200.GA503QC.009.bin) | ASUS ROG keyboard tool, shared in issue #2 | OK | blank |
| GA503QC | .409 | [FGA01200.GA503QC.409.bin](asus/GA503QC/FGA01200.GA503QC.409.bin) | ASUS ROG keyboard tool, shared in issue #2 | OK | blank |
| GA503QE | .009 | [FGA01200.GA503QE.009.bin](asus/GA503QE/FGA01200.GA503QE.009.bin) | ASUS ROG keyboard tool, shared in issue #2 | OK | blank |
| GA503QE | .409 | [FGA01200.GA503QE.409.bin](asus/GA503QE/FGA01200.GA503QE.409.bin) | ASUS ROG keyboard tool, shared in issue #2 | OK | blank |
| GA503QM | .009 | [FGA01200.GA503QM.009.bin](asus/GA503QM/FGA01200.GA503QM.009.bin) | ASUS ROG keyboard tool, shared in issue #2 | OK | blank |
| GA503QM | .409 | [FGA01200.GA503QM.409.bin](asus/GA503QM/FGA01200.GA503QM.409.bin) | ASUS ROG keyboard tool, shared in issue #2 | OK | blank |
| GA503QR | .009 | [FGA01200.GA503QR.009.bin](asus/GA503QR/FGA01200.GA503QR.009.bin) | ASUS ROG keyboard tool, shared in issue #2 | OK | blank |
| GA503QR | .409 | [FGA01200.GA503QR.409.bin](asus/GA503QR/FGA01200.GA503QR.409.bin) | ASUS ROG keyboard tool, shared in issue #2 | OK | blank |
| GA503QS | .009 | [FGA01200.GA503QS.009.bin](asus/GA503QS/FGA01200.GA503QS.009.bin) | ASUS ROG keyboard tool, shared in issue #2 | OK | blank |
| GA503QS | .409 | [FGA01200.GA503QS.409.bin](asus/GA503QS/FGA01200.GA503QS.409.bin) | ASUS ROG keyboard tool, shared in issue #2 | OK | blank |
| GU603VV | .419 | [FGA00000.GU603VV.419.bin](GU603VV/FGA00000.GU603VV.419.bin) | dump from a real laptop (#11), one leaked bit in app B fixed, booted | BAD | OK |
| GU603ZM | .004 | [FGA01300.GU603ZM.004.bin](GU603ZM/FGA01300.GU603ZM.004.bin) | dump from a real laptop (#20), one leaked bit in app A fixed, booted | OK | blank |
| GU603ZM | .404 | [FGA01300.GU603ZM.404.bin](GU603ZM/FGA01300.GU603ZM.404.bin) | dump from a real laptop (#13), one leaked bit in app A fixed, booted | OK | blank |
| GU605 | .415 | [FGA00000.GU605.415.bin](GU605/FGA00000.GU605.415.bin) | dump from a real laptop | OK | BAD |
| GV601RW | .402 | [FGA01300.GV601RW.402.bin](GV601RW/FGA01300.GV601RW.402.bin) | dump from a real laptop (#18), one leaked bit in app A fixed, booted | OK | blank |
| GX650PZ | .304 | [FGA01400.GX650PZ.304.bin](GX650PZ/FGA01400.GX650PZ.304.bin) | dump from a real laptop (#14), one leaked bit in app A fixed, booted | OK | blank |
| H7606WP | .005 | [FGA00000.H7606WP.005.bin](H7606WP/FGA00000.H7606WP.005.bin) | dump from a real laptop (#3), half written app A rewritten from the official ASUS CFU payload, booted | OK | OK |
<!-- index:end -->

## GU605 .415

dumped from my own GU605MI on 2026-11-07 in ISP mode, two passes, identical. app A is exactly what fixed my keyboard.

app B is left as it was in the dump: two leaked bits, bad checksum. I could guess which bits (one of them for sure), but a checksum match doesn't prove the guess, and a wrong B that still passes the checksum is worse than a broken one. with B broken the bootloader can only ever run A, and if A dies the chip goes back to 048D:89DB where you can flash it again. so only app A from this file is used, itefix refuses to write a slot whose checksum is bad.

## GA402XZ .019 and GU603VV .419

both from people whose keyboards came back with itefix. both chips start app B first, and in both the A copy is broken (a different build, way off, looks like an update that never finished). so only B from these files is used:

- **GA402XZ .019** from mooseindex ([#9](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/9), [#12](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/12)): one leaked bit in B at `0x36C19` (`20` -> `00`), in a run of zeros, same sector as one of mine
- **GU603VV .419** from madman228-fix ([#11](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/11)): one leaked bit in B at `0x272FF` (`30` -> `10`), the register in `sethi $r3, #0xf01` that should be `$r1`. found without a clean dump, by lining the code up with every other image in this folder

in both cases the keyboard booted from exactly this B, that's the proof, not the checksum. by hand: `sudo itefix refresh --ref <file> --slots B`.

## H7606WP .005

from doqix ([#3](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/3)). app A was half written (32 bytes, then FF, the rest an older build), app B fine and selected, and the chip still went to update mode on every cold start. app A was rewritten from the official image, since then 5 of 5 hard power offs and 3 of 3 EC resets were fine. both copies in this file are the official .005, byte for byte.

the official image comes with Windows: the ASUS Component Firmware Update driver (`itemcufirmwareupdate.inf`, 11.82.0.5) keeps `H7606WP_REG.payload.bin` (also WM and WH) in the driver store. format: records of `u32 address (LE)`, `u8 length = 0x20`, 32 data bytes. `0x00000-0x117FF` is app A (flash `0x2000-0x137FF`), `0x11800-0x22FFF` app B (flash `0x20000-0x317FF`). the updater never repairs a half written A by itself: the chip runs .005 from B and says it's up to date.

## GU603ZM .404

from rcouto1995 ([#13](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/13)). app B is blank on this generation, app A had one leaked bit at `0x1918E` (`04` -> `00`), in 33 KB of zeros near the end of A. found without a clean dump of this model: it's the same build as the GU603ZW .404 from [#8](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/8), app A differs only in the checksum, the name and one model id (`movi $r2, #0x402`, the ZW has `0x403`). the checksum stored in the header (`0xd7f1`) is exactly the ZW one (`0xd7e6`) plus the name and the model id, so ASUS built it with `00` there. the keyboard booted from exactly this A. by hand: `sudo itefix refresh --ref <file> --slots A`.

## GX650PZ .304

from thatch45 ([#14](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/14)). Zephyrus Duo 16, firmware `FGA01400`, the same bootloader and 0x3FC00 layout as the GU603Z, app B blank. app A had one leaked bit at `0x1038D` (`59` -> `49`), in code: `sbi $r0, [$r6 + #0xa59]` that should be `#0xa49`. that function copies `0xa51..0xa57` to `0xa46..0xa4c` one byte at a time, and the same 16 bytes are in 67 other files here, always with `49`. found by lining the code up with the GU603ZM .404 (20446 of 25454 instructions match). the keyboard booted from exactly this A. by hand: `sudo itefix refresh --ref <file> --slots A`.

## GA401QM .005

from mohamedfashraf ([#16](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/16)). Zephyrus G14 2021, firmware `FGA01200`, the same bootloader and layout as the GA503 files in `asus/`. app A had one leaked bit at `0x16900` (`20` -> `00`): a lone byte in 40 KB of zeros after the code, where all 18 GA503 images have only zeros. with it cleared the keyboard works. by hand: `sudo itefix refresh --ref <file> --slots A`.

## by hand

```
curl -fsSLO https://github.com/TeaFaris/ite-upgrade-mode-fix/raw/main/firmware/asus/G614JI/FGA00000.G614JI.315
itefix info FGA00000.G614JI.315
sudo itefix flash FGA00000.G614JI.315
```

`flash` refuses if the bootloader in the file is not the one on your chip, try the other version of your model then. `refresh --ref` instead of `flash` if the file has the same version as your chip.

## send me yours

if itefix fixed your keyboard, or your dump shows app A checksum OK, and your model is not here yet: `itefix info` it, zip it (GitHub doesn't take .bin attachments), open an issue with the "share a dump" template, attach the zip. I'll add it: `cargo run -p itefix-tools -- add dump.bin --issue N` checks it, puts it here and updates the list, the model pages and the counts.

## по-русски

тут два вида файлов:

- **`asus/`**: официальные прошивки клавы от асуса, вытащенные без изменений из асусовских пакетов "ROG Keyboard Firmware Update" (ROGNkeyFWupdate V3.8.3.007 и V4.8.3.003, сайт поддержки асус, раздел Firmware). 47 моделей Strix. плюс `asus/GA503*`: официальные прошивки для 9 моделей Zephyrus G15 GA503, голые образы чипа из папки, куда асусовская утилита распаковывается в `%TEMP%`, скинули в [#2](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/2) (все суммы сходятся, загрузчик побайтно как на чипах GA401QC и GU603ZW, одна из них уже починила GA401QC в [#6](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/6)). асусовская утилита работает только на винде, с этими файлами itefix делает то же самое из линукса
- **остальное**: дампы с живых ноутов, для моделей где асус прошивку клавы не выкладывает (мой GU605)

выбирать руками ничего не надо. `sudo itefix fix` (на винде `itefix fix`) читает твой чип и только если твоя прошивка битая, качает файл отсюда: та же модель, та же ветка версии (первая цифра: .009 и .409 одной модели это две ветки, скорее всего два варианта клавы, не смешиваются), и загрузчик в файле должен побайтно совпасть с загрузчиком в чипе, сначала самая новая версия. чинит каждую битую копию в чипе, для которой есть чистая, так что файл полезен, даже если чистая в нём только одна копия. асус между некоторыми версиями менял загрузчик (у Strix 2025 года .214 и .317 разные), поэтому старые версии тоже лежат.

**GU605 .415** я сдампил со своего GU605MI 7 ноября 2026 в режиме обновления, два прохода, одинаковые. копия A это ровно то, что починило мою клаву. копию B я оставил как была в дампе: два утёкших бита, контрольная сумма не сходится. какие биты утекли можно угадать (один точно), но сошедшаяся сумма догадку не доказывает, а неправильная B с правильной суммой хуже битой. пока B битая, загрузчик может запустить только A, а если A умрёт, чип вернётся в 048D:89DB и его можно перешить. поэтому из этого файла используется только A.

**GA402XZ .019 и GU603VV .419** от людей, которым itefix вернул клаву. оба чипа стартуют с app B, а копия A у обоих битая (другая сборка, сумма далеко, похоже на недописанное обновление). поэтому из этих файлов берётся только B. GA402XZ от mooseindex ([#9](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/9), [#12](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/12)): один утёкший бит в B на `0x36C19` (`20` -> `00`). GU603VV от madman228-fix ([#11](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/11)): один утёкший бит в B на `0x272FF` (`30` -> `10`), регистр в `sethi $r3, #0xf01`, а должен быть `$r1`, нашёлся без чистого дампа сравнением кода со всеми остальными образами отсюда. в обоих случаях клава загрузилась ровно с этой B, это и есть доказательство, а не сумма. руками: `sudo itefix refresh --ref <файл> --slots B`.

**H7606WP .005** от doqix ([#3](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/3)). app A была недописана (32 байта, потом FF, дальше старая сборка), app B живая и выбрана, а чип всё равно уходил в режим обновления на каждом холодном старте. A переписали из официального образа, после этого 5 из 5 жёстких выключений и 3 из 3 сбросов EC прошли нормально. обе копии в файле это официальная .005 байт в байт. официальный образ есть в самой винде: драйвер ASUS Component Firmware Update (`itemcufirmwareupdate.inf`, 11.82.0.5) хранит `H7606WP_REG.payload.bin` (и WM, WH) в хранилище драйверов. формат: записи `u32 адрес (LE)`, `u8 длина = 0x20`, 32 байта данных. `0x00000-0x117FF` это app A (флеш `0x2000-0x137FF`), `0x11800-0x22FFF` app B (флеш `0x20000-0x317FF`). сам апдейтер недописанную A не чинит: чип работает на .005 из B и отвечает, что обновлять нечего.

**GU603ZM .404** от rcouto1995 ([#13](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/13)). app B на этом поколении пустая, в app A был один утёкший бит на `0x1918E` (`04` -> `00`), посреди 33 КБ нулей в конце A. нашёлся без чистого дампа этой модели: это та же сборка, что GU603ZW .404 из [#8](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/8), app A отличается только суммой, названием и одним номером модели (`movi $r2, #0x402`, у ZW `0x403`). сумма в заголовке (`0xd7f1`) ровно как у ZW (`0xd7e6`) плюс название и номер модели, значит асус собирал её с `00` в этом месте. клава загрузилась ровно с этой A. руками: `sudo itefix refresh --ref <файл> --slots A`.

**GX650PZ .304** от thatch45 ([#14](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/14)). Zephyrus Duo 16, прошивка `FGA01400`, тот же загрузчик и та же разметка с таблицей на 0x3FC00, что у GU603Z, app B пустая. в app A был один утёкший бит на `0x1038D` (`59` -> `49`), в коде: `sbi $r0, [$r6 + #0xa59]`, а должно быть `#0xa49`. эта функция по байту копирует `0xa51..0xa57` в `0xa46..0xa4c`, и те же 16 байт есть ещё в 67 файлах отсюда, везде с `49`. нашёлся сравнением кода с GU603ZM .404 (совпадают 20446 из 25454 инструкций). клава загрузилась ровно с этой A. руками: `sudo itefix refresh --ref <файл> --slots A`.

**GA401QM .005** от mohamedfashraf ([#16](https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/16)). Zephyrus G14 2021, прошивка `FGA01200`, тот же загрузчик и та же разметка, что у файлов GA503 в `asus/`. в app A был один утёкший бит на `0x16900` (`20` -> `00`): одинокий байт посреди 40 КБ нулей после кода, а у всех 18 образов GA503 там только нули. без него клава работает. руками: `sudo itefix refresh --ref <файл> --slots A`.

**руками:** команды выше. `flash` откажется если загрузчик в файле не такой как в чипе, тогда бери другую версию своей модели. если версия та же что в чипе, вместо `flash` можно `refresh --ref`.

**скинь свой.** если itefix починил тебе клаву или в твоём дампе app A checksum OK, а твоей модели тут ещё нет: проверь `itefix info`, запакуй в zip (.bin гитхаб не принимает), открой issue по шаблону "share a dump" и прикрепи. добавлю: `cargo run -p itefix-tools -- add dump.bin --issue N` проверяет его, кладёт сюда и обновляет список, страницы моделей и счётчики.
