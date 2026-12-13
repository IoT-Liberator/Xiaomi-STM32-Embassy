*** Settings ***
Documentation     The MCU's update end to end: the ESP32's own update code (sim/e2e/update_host.c names the
...               sources) drives the simulated MCU over its UART, through the application's update entry and a
...               bootloader, to the new image running. The bootloader and the stock application are STAND-INS
...               (sim/standin), because the manufacturer's images are not in this repository.
...               docs/rust-rewrite/END_TO_END_SIMULATION.md says what this shows and what it cannot.
Resource          ${RENODEKEYWORDS}
Library           ${CURDIR}/E2eUpdate.py
Test Tags         e2e
Test Setup        Prepare Unit
Test Teardown     Run Keywords    Stop Esp32 Side    AND    Test Teardown

*** Variables ***
${MODELS}         ${CURDIR}/../models
${PLATFORM}       ${CURDIR}/../platforms/ac-m6-b01-e2e.repl
# Set by sim/e2e/run.sh.
${STANDIN_DIR}    ${CURDIR}/../../standin/target/thumbv7em-none-eabihf/release
${APP_SLOT}       ${CURDIR}/../../../mcu/target/pack/app-3h-sim.signed.slot.bin
${APP_KEY}        ${EMPTY}
${HOST}           ${CURDIR}/../../../build/e2e/update-host
${FLAG}           0x08008000
${APP_VECTORS}    0x0800C200
# A byte of the primary slot that the copy of this firmware reaches about half way: offset 0x9C00.
${COPY_MIDDLE}    0x08015C00

*** Keywords ***
Prepare Unit
    ${model_dir}=    Monitor Path    ${MODELS}
    ${platform_file}=    Monitor Path    ${PLATFORM}
    FOR    ${model}    IN    FanModel    PmsModel    Sht3xModel    Ee24Model    TouchModel    CompareZeroFix    Ssd1327Model    FlashEraseFix    WriteTrap
        Execute Command    include @${model_dir}/${model}.cs
    END
    Execute Command    mach create
    Execute Command    machine LoadPlatformDescription @${platform_file}
    # Virtual time need not wait for the host's clock while the processor sleeps.
    Execute Command    emulation SetAdvanceImmediately true
    # This Renode release warns at every write of the PG and LOCK bits (SIMULATION.md): tens of thousands of
    # lines per copy. Errors still show.
    Execute Command    logLevel 3 sysbus.flash_controller
    ${stock_slot}=    Prepare Images    ${STANDIN_DIR}    ${APP_SLOT}
    Connect Mcu Uart
    Start Esp32 Side    ${HOST}    ${APP_SLOT}    ${stock_slot}    ${APP_KEY}

Power On With
    [Documentation]    A unit whose primary slot holds `image` (`stock`: the stand-in stock application; `app`: this
    ...    project's firmware), started from its reset vector: the bootloader verifies the slot and hands off.
    [Arguments]    ${image}
    Load Mcu Flash    ${image}
    Execute Command    sysbus.cpu Reset

Stock Application Should Be Running
    [Documentation]    The stand-in stock application: it polls and never answers service 91, so the ESP32 stays on
    ...    plain MIIO with it.
    Mark
    Run Until    polls >= 3 and word(0xE000ED08) == ${APP_VECTORS}    3000
    State Should Be    probe != 'armed' and b'properties_changed 91' not in sent
    Slot Should Hold    primary    stock
    State Should Be    byte(${FLAG}) == 0

This Firmware Should Be Running
    [Documentation]    This project's firmware: it answers the ESP32's probe of 91:1, which arms service 91, and
    ...    reports its version (91:5) and capabilities (91:2, bit 1: the pairing code on the panel).
    Mark
    Run Until    probe == 'armed' and version != '-'    15000
    State Should Be    caps & 1
    Slot Should Hold    primary    app
    State Should Be    byte(${FLAG}) == 0

Transfer Should Complete
    [Arguments]    ${limit_ms}=90000
    Run Until    link == 'ended'    ${limit_ms}
    State Should Be    sender == 'sent' and error == 'ok' and started == 1 and percent == 100

*** Test Cases ***
Upgrade From The Stock Application To This Firmware
    [Documentation]    First installation: a stock MCU on MIIO. The sender answers its poll with the offer; the
    ...    application enters its bootloader; the bootloader takes the image, copies it and starts it.
    Power On With    stock
    Stock Application Should Be Running
    Mark
    Request Install    app
    Transfer Should Complete
    # The offer went out twice: to the application, then to the bootloader it restarted into.
    State Should Be    sent.count(b'result ') == 2 and sent.count(b'C') >= 1
    This Firmware Should Be Running
    # The new firmware reports the image it runs (91:4, 91:5): the ESP32 confirms it is the one it sent.
    Run Until    verdict == 'confirmed'    15000
    Slot Should Hold    staging    app
    Bootloader Sectors Should Be Untouched

Downgrade From This Firmware To The Stock Application
    [Documentation]    The way back, the stock way too: the sender answers a poll with `down update_fw`, the
    ...    firmware stops the fan, writes the flag and resets, and the bootloader takes the stored stock image.
    Power On With    app
    This Firmware Should Be Running
    Mark
    Request Install    stock
    Run Until    link == 'transfer'    10000
    # The UART has changed hands; the firmware has not written the flag yet or is about to.
    Run Until    byte(${FLAG}) != 0    2000
    Transfer Should Complete
    # This firmware says nothing after `down update_fw`: the one `result` is the bootloader's.
    State Should Be    sent.count(b'result ') == 1
    Stock Application Should Be Running
    # A firmware answers that does not report an image: seen, not confirmed.
    Run Until    verdict == 'observed'    15000
    Slot Should Hold    staging    stock
    Bootloader Sectors Should Be Untouched

Round Trip Without A Power Cycle
    [Documentation]    Both directions on one unit, one after the other.
    Power On With    stock
    Stock Application Should Be Running
    Request Install    app
    Transfer Should Complete
    This Firmware Should Be Running
    Request Install    stock
    Transfer Should Complete
    Stock Application Should Be Running
    Request Install    app
    Transfer Should Complete
    This Firmware Should Be Running
    Bootloader Sectors Should Be Untouched

An Image Signed With Another Key Is Refused Before Anything Is Erased
    [Documentation]    docs/MCU_UPDATE.md, "Who made the image": the ESP32 restarts with a firmware that trusts another
    ...    key than the one the stored image is signed with. The image is not offered: the MCU is sent nothing but the
    ...    answer to its polls, its bootloader opens no session and nothing on it is erased or written.
    Power On With    stock
    Stock Application Should Be Running
    Esp32 Trusts Another Key
    Install Should Be Refused    app
    Mark
    Run Until    polls >= 5    5000
    State Should Be    link == 'idle' and b'result' not in sent and byte(${FLAG}) == 0
    Stock Application Should Be Running
    Slot Should Be Erased    staging
    Bootloader Sectors Should Be Untouched

MCU Power Cut During The Transfer Keeps The Old Firmware And A Repeat Succeeds
    [Documentation]    docs/MCU_UPDATE.md, "MCU loses power during the transfer": the sender runs out of retries,
    ...    the bootloader's window reopens because the flag is still set, closes, and the old firmware starts.
    Power On With    app
    This Firmware Should Be Running
    Request Install    stock
    Run Until    link == 'transfer' and percent >= 40    30000
    Mcu Loses Power
    State Should Be    byte(${FLAG}) == 0xFF
    Run Until    link == 'ended'    40000
    State Should Be    sender == 'stopped' and error == 'no-reply' and started == 1
    # The window (about 20 s) has closed or closes now; then the old firmware is back, unchanged.
    Run Until    byte(${FLAG}) == 0    30000
    This Firmware Should Be Running
    State Should Be    not slot('staging', 'stock')
    Request Install    stock
    Transfer Should Complete
    Stock Application Should Be Running
    Bootloader Sectors Should Be Untouched

MCU Power Cut During The Copy Still Ends With The New Firmware
    [Documentation]    STOCK_BOOTLOADER.md section 7: the copy from staging can be cut at any point; staging is
    ...    not modified by it, so a later start finishes the job.
    Power On With    stock
    Stock Application Should Be Running
    Request Install    app
    Transfer Should Complete
    # The bootloader resets, checks the staging slot, erases the primary slot and copies. Flash operations
    # take no time in this simulator, so the copy cannot be caught by the clock: the processor is stopped at
    # its write to the middle of the image instead (models/WriteTrap.cs). The bootloader acknowledged the
    # end of the transmission and reset; it waits 100 ms before it looks at the slots, so there is time to arm.
    Execute Command    sysbus.trap Arm ${COPY_MIDDLE}
    Run Until    trapped() == 1    2000
    State Should Be    slot('staging', 'app') and not slot('primary', 'app') and not slot('primary', 'stock')
    Mcu Loses Power
    This Firmware Should Be Running
    Slot Should Hold    staging    app
    Bootloader Sectors Should Be Untouched

ESP32 Restart During The Transfer Keeps The Old Firmware And A Repeat Succeeds
    [Documentation]    docs/MCU_UPDATE.md, "Transfer breaks off": the receiver gives up after 32 waits, goes back
    ...    to polling, its window closes and the old firmware starts. A second transfer waits for that.
    Power On With    stock
    Stock Application Should Be Running
    Request Install    app
    Run Until    link == 'transfer' and percent >= 30    30000
    Esp32 Restarts
    Mark
    # 32 waits of 500 ms, three cancel bytes, the rest of the window, the reset.
    Run Until    sent.count(b'\\x18') >= 3    20000
    Run Until    byte(${FLAG}) == 0    30000
    Stock Application Should Be Running
    State Should Be    not slot('staging', 'app')
    Request Install    app
    Transfer Should Complete
    This Firmware Should Be Running
    Bootloader Sectors Should Be Untouched
