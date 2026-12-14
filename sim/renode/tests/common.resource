*** Settings ***
Resource          ${RENODEKEYWORDS}
Library           OperatingSystem
Library           Collections
Library           Process
Library           MiioHost.py

*** Variables ***
${BRAKE}          False
${MODEL}          ${CURDIR}/../models/FanModel.cs
${PMS_MODEL}      ${CURDIR}/../models/PmsModel.cs
${TH_MODEL}       ${CURDIR}/../models/Sht3xModel.cs
${NV_MODEL}       ${CURDIR}/../models/Ee24Model.cs
${TOUCH_MODEL}    ${CURDIR}/../models/TouchModel.cs
${TIMEFIX_MODEL}  ${CURDIR}/../models/CompareZeroFix.cs
${OLED_MODEL}     ${CURDIR}/../models/Ssd1327Model.cs
${ELF}            ${CURDIR}/../../../mcu/target/sim/thumbv7em-none-eabihf/release/app-3h
${DEMAND_HZ}      1000
${ISER0}          0xE000E100
${PLATFORM}       ${CURDIR}/../platforms/ac-m6-b01.repl

*** Keywords ***
Execute File Command
    [Documentation]    Escape spaces only in the monitor argument. Keep ordinary paths for Python and Process.
    [Arguments]    ${command}    ${path}    ${suffix}=${EMPTY}
    ${escaped}=    Evaluate    $path.replace(" ", chr(92) + " ")
    ${tail}=    Evaluate    " " + $suffix if $suffix else ""
    Execute Command    ${command} @${escaped}${tail}

Preset Stock Hand-Off State
    [Documentation]    State the stock bootloader leaves behind (STOCK_BOOTLOADER.md 4.3): interrupt lines 15, 57, 58 and 70
    ...    enabled, SysTick counting with its interrupt off, both USARTs enabled; plus the unused line (see Variables).
    ...    Nothing is pending yet: on the device a request that is pending while the bootloader runs is served there.
    Execute Command    sysbus WriteDoubleWord ${ISER0} 0x00008020
    Execute Command    sysbus WriteDoubleWord 0xE000E104 0x06000000
    Execute Command    sysbus WriteDoubleWord 0xE000E108 0x00000040
    Execute Command    sysbus WriteDoubleWord 0xE000E014 0x3E7F
    Execute Command    sysbus WriteDoubleWord 0xE000E010 0x5
    Execute Command    sysbus WriteDoubleWord 0x4001100C 0x200C
    Execute Command    sysbus WriteDoubleWord 0x4000440C 0x200C

Install Loader Epilogue
    [Documentation]    Stands in for the last instructions of the bootloader, in its own flash and on its own stack:
    ...    four no-ops, then load the reset entry from the slot's vector table and call it. Starting the processor
    ...    here, instead of at the reset entry, lets a request arrive before our first instruction the way it does on
    ...    the device. (A request asserted before the simulated processor has started at all is not delivered
    ...    properly by Renode 1.16.1 afterwards, whatever the firmware does.)
    ${vector}=    Execute Command    sysbus ReadDoubleWord 0x0800C204
    FOR    ${address}    IN    0x08000100    0x08000102    0x08000104    0x08000106
        Execute Command    sysbus WriteWord ${address} 0xBF00
    END
    # ldr r0, [pc, #4]; blx r0; b .; literal: the reset entry.
    Execute Command    sysbus WriteWord 0x08000108 0x4801
    Execute Command    sysbus WriteWord 0x0800010A 0x4780
    Execute Command    sysbus WriteWord 0x0800010C 0xE7FE
    Execute Command    sysbus WriteDoubleWord 0x08000110 ${vector.strip()}
    Execute Command    cpu SP 0x20001000
    Execute Command    cpu PC 0x08000100

Prepare Machine
    Execute File Command    include    ${MODEL}
    Execute File Command    include    ${PMS_MODEL}
    Execute File Command    include    ${TH_MODEL}
    Execute File Command    include    ${NV_MODEL}
    Execute File Command    include    ${TOUCH_MODEL}
    Execute File Command    include    ${TIMEFIX_MODEL}
    Execute File Command    include    ${OLED_MODEL}
    Execute Command    mach create
    Execute File Command    machine LoadPlatformDescription    ${PLATFORM}
    Execute File Command    sysbus LoadELF    ${ELF}
    # As the stock bootloader does before it calls the reset entry: select the slot's vector table.
    Execute Command    cpu VectorTableOffset 0x0800C200
    IF    ${BRAKE}
        Execute Command    sysbus.fan BrakeEnabled true
    END

Run Ms
    [Arguments]    ${ms}
    ${seconds}=    Evaluate    ${ms} / 1000
    Execute Command    emulation RunFor "${seconds}"

Fan Value
    [Arguments]    ${property}
    ${text}=    Execute Command    sysbus.fan ${property}
    ${value}=    Evaluate    int($text.strip(), 0)
    RETURN    ${value}

Brake Should Be
    [Arguments]    ${expected}    ${message}
    ${text}=    Execute Command    sysbus.fan BrakeAsserted
    ${value}=    Evaluate    $text.strip()
    Should Be Equal As Strings    ${value}    ${expected}    msg=${message}

PC2 Mode Should Be
    [Documentation]    GPIOC MODER field of PC2 as the firmware left it: 0 input (reset), 1 output.
    [Arguments]    ${expected}    ${message}
    ${text}=    Execute Command    sysbus ReadDoubleWord 0x40020800
    ${mode}=    Evaluate    (int($text.strip(), 0) >> 4) & 3
    Should Be Equal As Integers    ${mode}    ${expected}    msg=${message}

Brake Order Should Hold
    ${violations}=    Fan Value    BrakeOrderViolations
    Should Be Equal As Integers    ${violations}    0    msg=brake: clock and brake order violated

Model Shadow Should Match Timer
    [Documentation]    The fan model's view of TIM5 must agree with the timer registers for the whole test.
    ${mismatches}=    Fan Value    ShadowMismatches
    ${mask}=    Fan Value    ShadowMismatchMask
    Should Be Equal As Integers    ${mismatches}    0    msg=model: fan model shadow diverged from the timer registers (mask ${mask}: 1 deadline counting, 4 CR1, 8 CCER, 16 PSC, 32 ARR)

Clock Should Be
    [Arguments]    ${expected}
    ${clock}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${clock}    ${expected}

Wait For Clock
    [Arguments]    ${expected}    ${max_ms}=1000    ${failure}=Clock did not reach expected value
    FOR    ${index}    IN RANGE    0    ${max_ms}    10
        Run Ms    10
        ${clock}=    Fan Value    ClockHz
        IF    int($clock) == int($expected)    RETURN
    END
    Fail    ${failure}

Start Healthy Fan
    [Arguments]    ${failure}=Clock did not reach expected value
    Wait For Clock    ${DEMAND_HZ}    1000    ${failure}
    Run Ms    300

Start Fault Log
    ${id}=    Evaluate    uuid.uuid4().hex    modules=uuid
    ${log}=    Join Path    ${TEMPDIR}    fault-defmt-${id}.log
    Remove File    ${log}
    Execute File Command    sysbus.usart2 CreateFileBackend    ${log}    true
    Set Test Variable    ${FAULT_LOG}    ${log}

Fault Log Should Contain
    [Arguments]    @{expected}
    Execute File Command    sysbus.usart2 CloseFileBackend    ${FAULT_LOG}
    ${result}=    Run Process    sh    -c    "$1" -e "$2" < "$3"    sh    %{DEFMT_PRINT=defmt-print}    ${ELF}    ${FAULT_LOG}
    Should Be Equal As Integers    ${result.rc}    0    msg=fault: defmt decoding failed
    FOR    ${text}    IN    @{expected}
        Should Contain    ${result.stdout}    ${text}    msg=fault: missing expected log ${text}
    END

Prepare Link Machine
    [Documentation]    The machine with a MIIO host on USART1 (MiioHost.py) standing in for our ESP32.
    Prepare Machine
    ${id}=    Evaluate    uuid.uuid4().hex    modules=uuid
    Host Start    ${TEMPDIR}/miio-${id}.bin

Link Teardown
    Host Stop

Establish Link
    [Documentation]    Identity lines and the first poll answered, then the 91:1 probe: service 91 is armed.
    Host Establish

Key Counts
    [Documentation]    The presses the firmware recognised so far (sim build, SIM_KEY_EVENTS): short and long
    ...    for key 0 (touch), then for key 1 (rear button).
    ${address}=    Execute Command    sysbus GetSymbolAddress "SIM_KEY_EVENTS"
    ${base}=    Evaluate    int($address.strip(), 0)
    ${counts}=    Evaluate    []
    FOR    ${index}    IN RANGE    4
        ${word}=    Execute Command    sysbus ReadDoubleWord ${base + 4 * ${index}}
        Evaluate    $counts.append(int($word.strip(), 0))
    END
    RETURN    ${counts}

Observe Keys
    [Documentation]    Runs ${duration} ms with the MIIO host answering and returns the presses recognised
    ...    meanwhile, as {id, action} with action Press or LongPress.
    [Arguments]    ${duration}
    ${before}=    Key Counts
    Host Run    ${duration}
    ${after}=    Key Counts
    ${events}=    Key Events Between    ${before}    ${after}
    RETURN    ${events}

Run Host Ms
    [Arguments]    ${ms}
    Host Run    ${ms}

Wait For Link Clock
    [Documentation]    As Wait For Clock, with the MIIO host answering.
    [Arguments]    ${expected}    ${limit}=1000    ${message}=ClockHz did not reach expected value
    FOR    ${elapsed}    IN RANGE    0    ${limit}    10
        Host Run    10
        ${clock}=    Fan Value    ClockHz
        IF    int($clock) == int($expected)    RETURN
    END
    Fail    ${message}

Reset Should Have Been Requested
    [Arguments]    ${message}
    # Renode 1.16.1 leaves the CPU idle after reset; both registers return to reset values.
    ${vtor}=    Execute Command    sysbus ReadDoubleWord 0xE000ED08
    Should Be Equal As Integers    ${vtor.strip()}    0    msg=${message}
    ${arr}=    Execute Command    sysbus ReadDoubleWord 0x40000C2C
    Should Be Equal As Integers    ${arr.strip()}    0xFFFFFFFF    msg=${message}


Buzzer Sounding
    ${cr1}=    Execute Command    sysbus ReadDoubleWord 0x40010400
    ${ccer}=    Execute Command    sysbus ReadDoubleWord 0x40010420
    ${arr}=    Execute Command    sysbus ReadDoubleWord 0x4001042C
    ${ccr}=    Execute Command    sysbus ReadDoubleWord 0x4001043C
    ${result}=    Evaluate    bool(int($cr1.strip(), 0) & 1 and int($ccer.strip(), 0) & 0x100 and 0 < int($ccr.strip(), 0) <= int($arr.strip(), 0))
    RETURN    ${result}
