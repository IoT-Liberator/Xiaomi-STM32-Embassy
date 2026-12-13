*** Settings ***
Resource          common.resource
Test Tags         handoff
Test Setup        Prepare Machine

*** Variables ***
${ELF}            ${CURDIR}/../../../mcu/target/sim/thumbv7em-none-eabihf/release/app-3h
${PLATFORM}       ${CURDIR}/../platforms/ac-m6-b01.repl
# Interrupt line 5 (RCC): this firmware has no handler for it and never enables it. It stands for
# any line a previous stage left enabled. The lines the stock bootloader really leaves enabled
# (15, 57, 58, 70) are DMA lines that the HAL enables again with its own handlers, so they
# cannot show the difference after HAL start-up.
${UNUSED_LINE}    0x00000020
${ISPR0}          0xE000E200
@{DMA_LINES}      15    57    58    70
@{LEFT_OVER_LINES}    5    @{DMA_LINES}

*** Keywords ***
Unused Line Should Be Disabled
    ${text}=    Execute Command    sysbus ReadDoubleWord ${ISER0}
    ${bits}=    Evaluate    int($text.strip(), 0) & ${UNUSED_LINE}
    Should Be Equal As Integers    ${bits}    0    msg=handoff: a left-over interrupt line is still enabled

*** Test Cases ***
Firmware Starts Normally From The Stock Hand-Off State
    [Documentation]    A request on a left-over line arrives after our start-up code ran. Without the clean-up it reaches
    ...    the unhandled-interrupt fault stop and the firmware halts.
    Preset Stock Hand-Off State
    Run Ms    1
    Execute Command    sysbus WriteDoubleWord ${ISPR0} ${UNUSED_LINE}
    Wait For Clock    ${DEMAND_HZ}    3000    handoff: fan did not start
    Run Ms    300
    ${clock}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${clock}    ${DEMAND_HZ}    msg=handoff: fan did not keep running
    Unused Line Should Be Disabled

A Request Arriving Around The Hand-Off Never Reaches A Run-Time Handler
    [Documentation]    The bootloader has selected the slot's vector table and is about to call the reset entry when the
    ...    lines it leaves enabled, and the stand-in line, raise their requests. One is taken at once, through the slot's
    ...    table: the start-up stub masks interrupts and resumes, the hand-off completes and the firmware starts as
    ...    usual. A run-time handler here would run with uninitialised RAM (line 5 would end in the fault stop), and a
    ...    stub that only returned would be entered again for ever because its source stays asserted.
    Preset Stock Hand-Off State
    Install Loader Epilogue
    Execute Command    cpu ExecutionMode SingleStep
    Start Emulation
    Execute Command    cpu Step 2
    FOR    ${line}    IN    @{LEFT_OVER_LINES}
        Execute Command    sysbus.nvic OnGPIO ${line} true
    END
    # Exception entry, the stub's two instructions, and one more instruction of the loader.
    Execute Command    cpu Step 4
    ${primask}=    Execute Command    cpu GetRegister "PRIMASK"
    Should Be Equal As Integers    ${primask}    1    msg=handoff: the start-up table did not mask interrupts
    ${psr}=    Execute Command    cpu GetRegister "CPSR"
    ${exception}=    Evaluate    int($psr.strip(), 0) & 0x1FF
    Should Be Equal As Integers    ${exception}    0    msg=handoff: still inside an exception handler
    Execute Command    pause
    Execute Command    cpu ExecutionMode Continuous
    # On the device the clean-up's peripheral reset removes the DMA requests; here the test drives the lines. The
    # stand-in line stays asserted for good: the firmware never enables it again.
    FOR    ${line}    IN    @{DMA_LINES}
        Execute Command    sysbus.nvic OnGPIO ${line} false
    END
    Wait For Clock    ${DEMAND_HZ}    3000    handoff: fan did not start after a request around the hand-off
    Run Ms    300
    ${clock}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${clock}    ${DEMAND_HZ}    msg=handoff: fan did not keep running
    Unused Line Should Be Disabled

Hand-Off Preset Is Visible Before The First Instruction
    [Documentation]    The simulator accepts the preset, so the test above is not vacuous.
    Preset Stock Hand-Off State
    ${text}=    Execute Command    sysbus ReadDoubleWord ${ISER0}
    ${bits}=    Evaluate    int($text.strip(), 0) & 0x00008020
    Should Be Equal As Integers    ${bits}    0x00008020    msg=handoff: preset interrupt enables not visible
    ${text}=    Execute Command    sysbus ReadDoubleWord 0xE000E104
    ${bits}=    Evaluate    int($text.strip(), 0) & 0x06000000
    Should Be Equal As Integers    ${bits}    0x06000000    msg=handoff: preset interrupt enables not visible
