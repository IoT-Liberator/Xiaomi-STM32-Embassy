*** Settings ***
Library           Process
Library           OperatingSystem
Resource          common.resource
Test Tags         smoke
Test Setup        Prepare Machine

*** Variables ***
${ELF}            ${CURDIR}/../../../mcu/target/sim/thumbv7em-none-eabihf/release/app-3h
${PLATFORM}       ${CURDIR}/../platforms/ac-m6-b01.repl

*** Test Cases ***
Boots From The Primary Slot
    [Documentation]    The simulator starts where the stock bootloader hands off: the slot's start-up vector table.
    ...    The firmware selects its run-time table itself, once RAM is initialised.
    ${vtor}=    Execute Command    cpu VectorTableOffset
    Should Be Equal As Integers    ${vtor}    0x0800C200    msg=smoke: the simulator must start from the slot's vector table
    Execute Command    emulation RunFor "0.1"
    ${vtor}=    Execute Command    cpu VectorTableOffset
    Should Be Equal As Integers    ${vtor}    0x0800C400    msg=smoke: the run-time vector table was not selected
    ${boot}=    Execute Command    sysbus ReadDoubleWord 0x08000000
    Should Be Equal As Integers    ${boot}    0x00000000

Runs From The PLL At 56 MHz
    [Documentation]    HSE on, PLL from HSE with M 8, N 56, P 2, Q 2, PLL selected, AHB /1, APB1 /2, APB2 /1.
    Execute Command    emulation RunFor "0.1"
    ${cfgr}=    Execute Command    sysbus ReadDoubleWord 0x40023808
    Should Be Equal As Integers    ${{ (int($cfgr.strip(), 0) >> 2) & 3 }}    2    msg=smoke: system clock is not the PLL
    Should Be Equal As Integers    ${{ (int($cfgr.strip(), 0) >> 4) & 0xF }}    0    msg=smoke: AHB is divided
    Should Be Equal As Integers    ${{ (int($cfgr.strip(), 0) >> 10) & 7 }}    4    msg=smoke: APB1 is not divided by 2
    Should Be Equal As Integers    ${{ (int($cfgr.strip(), 0) >> 13) & 7 }}    0    msg=smoke: APB2 is divided
    ${pll}=    Execute Command    sysbus ReadDoubleWord 0x40023804
    Should Be Equal As Integers    ${{ int($pll.strip(), 0) & 0x0F437FFF }}    0x02400E08    msg=smoke: PLL factors or source differ

Holds The Stock Start-up Levels On Lines Without A Driver
    [Documentation]    PA15, PC10 and PB9 are outputs at high level. PB8 belongs to the filter tag reader, which
    ...    runs only with it low: after the v17 pulse (high 10 ms) it is an output held low. The OLED lines
    ...    (PB12, PB14, PC6) belong to the display driver; display.robot checks them.
    Execute Command    emulation RunFor "0.1"
    FOR    ${port}    ${pin}    ${level}    IN
    ...    0x40020000    15    1
    ...    0x40020800    10    1
    ...    0x40020400    8    0
    ...    0x40020400    9    1
        ${moder}=    Execute Command    sysbus ReadDoubleWord ${port}
        ${odr}=    Execute Command    sysbus ReadDoubleWord ${{ hex(int($port, 0) + 0x14) }}
        Should Be Equal As Integers    ${{ (int($moder.strip(), 0) >> (2 * ${pin})) & 3 }}    1    msg=smoke: ${port} pin ${pin} is not an output
        Should Be Equal As Integers    ${{ (int($odr.strip(), 0) >> ${pin}) & 1 }}    ${level}    msg=smoke: ${port} pin ${pin} has the wrong level
    END

Logs Hello Over Defmt
    ${id}=    Evaluate    uuid.uuid4().hex    modules=uuid
    ${log}=    Join Path    ${TEMPDIR}    ac-m6-b01-defmt-${id}.log
    Remove File    ${log}
    Execute File Command    sysbus.usart2 CreateFileBackend    ${log}    true
    Execute Command    emulation RunFor "1.2"
    Execute File Command    sysbus.usart2 CloseFileBackend    ${log}
    ${result}=    Run Process    sh    -c    "$1" -e "$2" < "$3"    sh    %{DEFMT_PRINT=defmt-print}    ${ELF}    ${log}
    Should Be Equal As Integers    ${result.rc}    0
    Should Contain    ${result.stdout}    app-3h hello
    Should Contain    ${result.stdout}    heartbeat 2
