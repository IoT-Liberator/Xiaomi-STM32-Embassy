*** Settings ***
Resource          common.resource
Library           String
Test Tags         fault    safety
Test Setup        Prepare Machine
Test Teardown     Run Keywords    Link Teardown    AND    Model Shadow Should Match Timer    AND    Brake Order Should Hold    AND    Test Teardown

*** Keywords ***
Enter Through The Stand-In Loader
    [Documentation]    Stands in for the stock bootloader starting the image again. After a system reset request
    ...    Renode 1.16.1 leaves the processor halted with VTOR 0 and RAM contents kept (observed, SIMULATION.md);
    ...    the stand-in selects the slot's table, restores the hand-off state and resumes the processor.
    Preset Stock Hand-Off State
    Execute Command    cpu VectorTableOffset 0x0800C200
    Install Loader Epilogue
    Execute Command    cpu IsHalted false

Answer The Host
    [Documentation]    The healthy mark needs an answer from the host, so stand in for it from now on.
    ${started}=    Host Started
    IF    not ${started}
        ${id}=    Evaluate    uuid.uuid4().hex    modules=uuid
        Host Start    ${TEMPDIR}/miio-${id}.bin
    END
    Host Skip
    Host Wait Line    get_down    4000

Wait For Fault Healthy Mark
    Answer The Host
    FOR    ${elapsed}    IN RANGE    0    5000    50
        ${word}=    Execute Command    sysbus ReadDoubleWord 0x2003FFF0
        IF    int($word.strip(), 0) == 0xB07A00FF    RETURN
        Host Run    50
    END
    Fail    fault: healthy mark missing

Fault Record Should Be
    [Arguments]    ${expected}
    ${word}=    Execute Command    sysbus ReadDoubleWord 0x2003FFF0
    Should Be Equal As Integers    ${word.strip()}    ${expected}    msg=fault: wrong record

Fault Reset Should Not Have Been Requested
    [Arguments]    ${message}=fault: reset requested after the healthy mark
    ${vtor}=    Execute Command    sysbus ReadDoubleWord 0xE000ED08
    Should Be Equal As Integers    ${vtor.strip()}    0x0800C400    msg=${message}

Fault Before Mark Requests Reset
    [Arguments]    ${value}
    Start Healthy Fan    fault: fan did not start
    Run Ms    1000
    Fault Record Should Be    0xB07A01FE
    Inject Fault    ${value}
    Wait For Clock    0    50    fault: clock did not stop within 50 ms
    Reset Should Have Been Requested    fault: no reset before the healthy mark
    Clock Stays Stopped
    Fault Record Should Be    0xB07A01FE

Inject Fault
    [Arguments]    ${value}
    ${address}=    Execute Command    sysbus GetSymbolAddress "SIM_FAULT_REQUEST"
    ${address}=    Strip String    ${address}
    Execute Command    sysbus WriteDoubleWord ${address} ${value}

Clock Stays Stopped
    FOR    ${sample}    IN RANGE    50
        Run Ms    100
        ${clock}=    Fan Value    ClockHz
        Should Be Equal As Integers    ${clock}    0    msg=fault: clock restarted after fault
    END

Handler Stopped The Timer
    [Documentation]    Since the supervisor deadline gates the fan clock, a halted firmware loses the clock within 20 ms
    ...    anyway. The fault handler must not rely on that: it disables the timer itself, before the gate acts.
    ${enabled}=    Execute Command    sysbus.fan TimerEnabled
    Should Be Equal As Strings    ${enabled.strip()}    False    msg=fault: handler did not stop the timer
    ${stops}=    Fan Value    GateStops
    Should Be Equal As Integers    ${stops}    0    msg=fault: the deadline gate stopped the clock before the handler did

Fault Stops And Remains Stopped
    [Arguments]    ${value}    @{expected}
    Start Fault Log
    Start Healthy Fan    fault: fan did not start
    Run Ms    1000
    ${clock}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${clock}    ${DEMAND_HZ}    msg=fault: fan not running before injection
    Wait For Fault Healthy Mark
    Inject Fault    ${value}
    Wait For Clock    0    50    fault: clock did not stop within 50 ms
    Fault Reset Should Not Have Been Requested
    Handler Stopped The Timer
    Clock Stays Stopped
    Fault Reset Should Not Have Been Requested
    Fault Record Should Be    0xB07A00FF
    Fault Log Should Contain    @{expected}

Bool Value
    [Arguments]    ${property}
    ${text}=    Execute Command    sysbus.fan ${property}
    RETURN    ${text.strip()}

Running Fan With An Armed Deadline
    Start Fault Log
    Start Healthy Fan    deadline: fan did not start
    Run Ms    1000
    Wait For Fault Healthy Mark
    ${clock}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${clock}    ${DEMAND_HZ}    msg=deadline: fan not running before the fault
    ${open}=    Bool Value    GateOpen
    Should Be Equal As Strings    ${open}    True    msg=deadline: precondition, the deadline timer is not counting
    ${feeds}=    Fan Value    Feeds
    Should Be True    ${feeds} > 100    msg=deadline: precondition, the supervisor is not feeding the deadline

Clock Stopped Within The Deadline Of The Last Feed
    [Documentation]    Checks the configured deadline: the fan clock has no transitions later than 20 ms after the last feed
    ...    (the feed follows a completed supervisor step). The stop time is the model's; the keyword below checks it
    ...    against Renode's own timer. What a frozen clock line does to the motor is a hardware question.
    ${stopped}=    Fan Value    LastStopVirtualUs
    ${fed}=    Fan Value    LastFeedVirtualUs
    Should Be True    0 <= ${stopped} - ${fed} <= 20100    msg=deadline: clock outlived the deadline (${stopped} - ${fed} us after the last feed)
    ${stray}=    Fan Value    StoppedCountWrites
    Should Be Equal As Integers    ${stray}    1    msg=deadline: the count of the stopped deadline timer was rewritten

Wait For Renode Timer Expiry
    [Documentation]    Independent observation: steps 1 ms at a time until Renode's own TIM4 one-pulse implementation has
    ...    cleared CR1.CEN. Until then the fan clock must run; within 1 ms after it the model must have stopped it at
    ...    a time that agrees with the observation. The model computes the expiry from the registers; Renode's TIM4 may
    ...    reach it a few microseconds earlier (seen on the x86 release build: 5 us), hence the 50 us allowance below zero.
    [Arguments]    ${max_ms}    ${failure}
    FOR    ${step}    IN RANGE    ${max_ms}
        ${cr1}=    Execute Command    sysbus ReadDoubleWord 0x40000800
        ${counting}=    Evaluate    int($cr1.strip(), 0) & 1
        IF    not ${counting}    BREAK
        ${clock}=    Fan Value    ClockHz
        Should Be Equal As Integers    ${clock}    ${DEMAND_HZ}    msg=deadline: clock stopped while the deadline timer was still counting
        Run Ms    1
    END
    Should Be Equal As Integers    ${counting}    0    msg=${failure}
    ${observed}=    Fan Value    NowVirtualUs
    Run Ms    1
    ${clock}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${clock}    0    msg=${failure}
    ${stopped}=    Fan Value    LastStopVirtualUs
    Should Be True    -50 <= ${observed} - ${stopped} <= 1100    msg=deadline: model stop time ${stopped} disagrees with the timer expiry observed by ${observed}

Timer Enable Should Be
    [Arguments]    ${expected}    ${message}
    ${enabled}=    Bool Value    TimerEnabled
    Should Be Equal As Strings    ${enabled}    ${expected}    msg=${message}

Gate Stops Should Be
    [Arguments]    ${expected}
    ${stops}=    Fan Value    GateStops
    Should Be Equal As Integers    ${stops}    ${expected}    msg=deadline: hardware gate stop count

*** Test Cases ***
Three Faulting Starts End In The Loader Window
    [Documentation]    Re-enter through the stand-in loader after each reset, retaining and checking the actual record.
    [Teardown]    Test Teardown
    # Renode 1.16.1 forgets the ELF's symbols at the reset: look the address up once.
    ${request}=    Execute Command    sysbus GetSymbolAddress "SIM_FAULT_REQUEST"
    FOR    ${expected}    IN    0xB07A01FE    0xB07A02FD    0xB07A03FC
        Enter Through The Stand-In Loader
        Start Healthy Fan    fault: fan did not start
        Run Ms    1000
        Fault Record Should Be    ${expected}
        Execute Command    sysbus WriteDoubleWord ${request.strip()} 1
        Wait For Clock    0    50    fault: clock did not stop within 50 ms
        Reset Should Have Been Requested    fault: no reset before the healthy mark
        ${record}=    Execute Command    sysbus ReadDoubleWord 0x2003FFF0
        Should Be Equal As Integers    ${record.strip()}    ${expected}    msg=fault: record lost across the simulated reset
    END
    # Restore the loader hand-off and its SysTick return vector for the fourth entry.
    Enter Through The Stand-In Loader
    Execute Command    sysbus WriteWord 0x08000120 0x4770
    Execute Command    sysbus WriteDoubleWord 0x0800003C 0x08000121
    Run Ms    200
    ${pc}=    Execute Command    cpu PC
    Should Be Equal As Integers    ${pc.strip()}    0x0800010C    msg=fault: loader did not regain control after three faulting starts
    ${vtor}=    Execute Command    sysbus ReadDoubleWord 0xE000ED08
    Should Be Equal As Integers    ${vtor.strip()}    0x08000000
    ${ctrl}=    Execute Command    sysbus ReadDoubleWord 0xE000E010
    Should Be True    int($ctrl.strip(), 0) & 7 == 7
    ${primask}=    Execute Command    cpu GetRegister "PRIMASK"
    Should Be Equal As Integers    ${primask.strip()}    0
    ${sp}=    Execute Command    cpu SP
    Should Be Equal As Integers    ${sp.strip()}    0x20001000
    Fault Record Should Be    0xB07A00FF
    Clock Should Be    0
    ${episodes}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${episodes}    0    msg=fault: fan started during the loader window
    ${usart}=    Execute Command    sysbus ReadDoubleWord 0x4001100C
    Should Be True    int($usart.strip(), 0) & 0x2000 == 0x2000
    Run Ms    3500
    Fault Record Should Be    0xB07A00FF
    ${pc}=    Execute Command    cpu PC
    Should Be Equal As Integers    ${pc.strip()}    0x0800010C    msg=fault: loader did not regain control after three faulting starts
    ${episodes}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${episodes}    0    msg=fault: fan started during the loader window

A Panic Before The Healthy Mark Stops The Fan And Requests A Reset
    [Teardown]    Test Teardown
    Fault Before Mark Requests Reset    1

An Undefined Instruction Before The Healthy Mark Stops The Fan And Requests A Reset
    [Teardown]    Test Teardown
    Fault Before Mark Requests Reset    2

An Unexpected Interrupt Before The Healthy Mark Stops The Fan And Requests A Reset
    [Teardown]    Test Teardown
    Fault Before Mark Requests Reset    3

A Supervisor Panic Before The Healthy Mark Stops The Fan And Requests A Reset
    [Teardown]    Test Teardown
    Fault Before Mark Requests Reset    5

A Supervisor Stall Before The Healthy Mark Stops The Fan And Requests A Reset
    [Teardown]    Test Teardown
    Fault Before Mark Requests Reset    6

A Critical Section Stall Before The Healthy Mark Stops The Fan And Requests A Reset
    [Teardown]    Test Teardown
    Fault Before Mark Requests Reset    8

A Fault With A Damaged Record Halts
    Start Healthy Fan    fault: fan did not start
    Run Ms    1000
    Execute Command    sysbus WriteDoubleWord 0x2003FFF0 0x12345678
    Inject Fault    1
    Wait For Clock    0    50    fault: clock did not stop within 50 ms
    Fault Reset Should Not Have Been Requested    fault: reset requested without a valid record
    Handler Stopped The Timer
    Clock Stays Stopped
    Fault Record Should Be    0x12345678

A Fault Silences The Buzzer
    [Tags]    buzzer-fault
    [Setup]    Prepare Link Machine
    [Teardown]    Run Keywords    Link Teardown    AND    Model Shadow Should Match Timer    AND    Brake Order Should Hold    AND    Test Teardown
    Start Fault Log
    Start Healthy Fan    fault: fan did not start
    Wait For Fault Healthy Mark
    Establish Link
    # The panel chirps on the key going down: inject while it sounds.
    Execute Command    sysbus.gpioPortC.button Press
    FOR    ${elapsed}    IN RANGE    0    100    2
        Run Ms    2
        ${on}=    Buzzer Sounding
        IF    ${on}    BREAK
    END
    Should Be True    ${on}    msg=fault: buzzer did not start
    Inject Fault    1
    Wait For Clock    0    50    fault: clock did not stop within 50 ms
    Handler Stopped The Timer
    Fault Reset Should Not Have Been Requested
    ${ccr}=    Execute Command    sysbus ReadDoubleWord 0x4001043C
    Should Be Equal As Integers    ${ccr.strip()}    0    msg=fault: buzzer not silenced
    Execute Command    sysbus.gpioPortC.button Release
    FOR    ${i}    IN RANGE    20
        Run Ms    100
        ${on}=    Buzzer Sounding
        Should Not Be True    ${on}    msg=fault: buzzer restarted
        Clock Should Be    0
    END
    Fault Record Should Be    0xB07A00FF
    Fault Log Should Contain    fault: panic    injected

S3a Panic Stops The Clock And It Stays Stopped
    Fault Stops And Remains Stopped    1    fault: panic    injected

S3a Undefined Instruction Stops The Clock And It Stays Stopped
    [Documentation]    Renode delivers UsageFault (-10) through DefaultHandler; hardware escalates the disabled UsageFault to HardFault.
    Fault Stops And Remains Stopped    2    fault: unexpected interrupt -10

S3a Unexpected Interrupt Stops The Clock And It Stays Stopped
    Fault Stops And Remains Stopped    3    fault: unexpected interrupt 85

S3a HardFault Entry With An Exhausted Stack Stops The Clock
    [Documentation]    Jumps to the handler code with an exhausted stack; does not exercise CPU exception entry.
    Start Fault Log
    Start Healthy Fan    fault: fan did not start
    Run Ms    1000
    Wait For Fault Healthy Mark
    ${clock}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${clock}    ${DEMAND_HZ}    msg=fault: fan not running before injection
    ${handler}=    Execute Command    sysbus GetSymbolAddress "HardFault"
    ${pc}=    Evaluate    int($handler.strip(), 0) & ~1
    ${top_text}=    Execute Command    sysbus GetSymbolAddress "_stack_start"
    ${top}=    Evaluate    int($top_text.strip(), 0)
    Execute Command    sysbus.cpu SP 0x20000000
    Execute Command    sysbus.cpu PC ${pc}
    Wait For Clock    0    50    fault: clock did not stop within 50 ms
    Handler Stopped The Timer
    ${sp_text}=    Execute Command    sysbus.cpu SP
    ${sp}=    Evaluate    int($sp_text.strip(), 0)
    Should Be True    $top - 4096 <= $sp <= $top    msg=fault: MSP was not reloaded near stack start
    Clock Stays Stopped
    Fault Log Should Contain    fault: HardFault
    Fault Reset Should Not Have Been Requested

S3a Panic In The Supervisor Executor Stops The Clock And It Stays Stopped
    Fault Stops And Remains Stopped    5    fault: panic    injected supervisor panic

Fault After Door-Open Does Not Restart
    Start Fault Log
    Start Healthy Fan    fault: fan did not start
    Run Ms    1000
    Wait For Fault Healthy Mark
    Execute Command    sysbus.gpioPortB.door Press
    Wait For Clock    0    50    fault: door did not stop clock
    Inject Fault    1
    Run Ms    50
    Execute Command    sysbus.gpioPortB.door Release
    Clock Stays Stopped
    Fault Log Should Contain    fault: panic    injected
    Fault Reset Should Not Have Been Requested

Control Fan Runs For Five Seconds
    Start Healthy Fan    fault: fan did not start
    FOR    ${sample}    IN RANGE    50
        Run Ms    100
        ${clock}=    Fan Value    ClockHz
        Should Be Equal As Integers    ${clock}    ${DEMAND_HZ}    msg=fault: control fan stopped
    END

Fault Stop Asserts The Brake
    [Tags]    variant-brake
    Start Healthy Fan    fault: fan did not start
    Run Ms    1000
    Wait For Fault Healthy Mark
    # The line idles low (asserted) from reset: require the release first, so the check below is not vacuous.
    Brake Should Be    False    fault: precondition, brake not released while running
    ${edges_before}=    Fan Value    BrakeEdges
    Inject Fault    1
    Wait For Clock    0    50    fault: clock did not stop within 50 ms
    Brake Should Be    True    fault: brake not asserted after panic
    ${edges_after}=    Fan Value    BrakeEdges
    Should Be Equal As Integers    ${edges_after}    ${edges_before + 1}    msg=fault: brake line toggled more than once
    ${stopped}=    Fan Value    LastStopVirtualUs
    ${asserted}=    Fan Value    LastBrakeAssertVirtualUs
    Should Be True    ${asserted} >= ${stopped}    msg=fault: brake asserted before the clock stopped
    Run Ms    1000
    Brake Should Be    True    fault: brake released after panic
    Fault Reset Should Not Have Been Requested

Fan Timer Is Gated By The Deadline Timer
    [Documentation]    TIM5 SMCR selects gated mode on ITR2 (TIM4), TIM4 exports its enable as TRGO in one-pulse mode.
    [Tags]    deadline
    Running Fan With An Armed Deadline
    ${gated}=    Bool Value    Gated
    Should Be Equal As Strings    ${gated}    True    msg=deadline: fan timer is not gated
    ${cr1}=    Execute Command    sysbus ReadDoubleWord 0x40000800
    Should Be True    int($cr1.strip(), 0) & 0x9 == 0x9    msg=deadline: TIM4 is not counting in one-pulse mode
    Gate Stops Should Be    0

S3b Lost Supervisor Tick Stops The Clock And Halts
    [Documentation]    The compare (tick) interrupt is lost; the deadline interrupt still fires and runs the fault stop.
    [Tags]    deadline
    Running Fan With An Armed Deadline
    ${lost}=    Fan Value    NowVirtualUs
    # TIM4 DIER: CC1IE off, UIE on.
    Execute Command    sysbus WriteDoubleWord 0x4000080C 0x1
    Wait For Renode Timer Expiry    50    deadline: clock did not stop within 50 ms
    ${stopped}=    Fan Value    LastStopVirtualUs
    Should Be True    0 <= ${stopped} - ${lost} <= 50000    msg=deadline: clock did not stop within 50 ms
    Clock Stopped Within The Deadline Of The Last Feed
    Run Ms    10
    Timer Enable Should Be    False    deadline: the interrupt path did not stop the timer
    IF    ${BRAKE}    Brake Should Be    True    deadline: brake not asserted by the interrupt path
    Clock Stays Stopped
    Fault Log Should Contain    fault: supervisor deadline missed
    Fault Reset Should Not Have Been Requested

S3b Lost Timer Interrupts Close The Hardware Gate
    [Documentation]    Neither the tick nor the deadline interrupt arrives: the supervisor sleeps forever and only the gate acts.
    [Tags]    deadline
    Running Fan With An Armed Deadline
    ${lost}=    Fan Value    NowVirtualUs
    Execute Command    sysbus WriteDoubleWord 0x4000080C 0x0
    Wait For Renode Timer Expiry    50    deadline: clock did not stop within 50 ms
    ${stopped}=    Fan Value    LastStopVirtualUs
    Should Be True    0 <= ${stopped} - ${lost} <= 50000    msg=deadline: clock did not stop within 50 ms
    Clock Stopped Within The Deadline Of The Last Feed
    Gate Stops Should Be    1
    Timer Enable Should Be    True    deadline: something other than the gate stopped the timer
    Clock Stays Stopped

S3b Stalled Supervisor Is Preempted By The Deadline Interrupt
    [Documentation]    The supervisor spins at its own priority with interrupts enabled (e.g. a log call that never returns).
    [Tags]    deadline
    Running Fan With An Armed Deadline
    Inject Fault    6
    Wait For Renode Timer Expiry    200    deadline: clock did not stop after the supervisor stalled
    Clock Stopped Within The Deadline Of The Last Feed
    Run Ms    10
    Timer Enable Should Be    False    deadline: the interrupt path did not stop the timer
    IF    ${BRAKE}    Brake Should Be    True    deadline: brake not asserted by the interrupt path
    Clock Stays Stopped
    Fault Log Should Contain    fault: supervisor deadline missed
    Fault Reset Should Not Have Been Requested

Only The Supervisor Deadline Is Above The Critical-Section Mask
    [Documentation]    Critical sections raise BASEPRI to priority 1 (0x10). Any other line left at priority 0 could run
    ...    its handler inside a critical section and corrupt what the section protects.
    [Tags]    deadline
    Running Fan With An Armed Deadline
    FOR    ${word}    IN RANGE    25
        ${text}=    Execute Command    sysbus ReadDoubleWord ${{hex(0xE000E400 + 4 * ${word})}}
        ${value}=    Evaluate    int($text.strip(), 0)
        FOR    ${byte}    IN RANGE    4
            ${line}=    Evaluate    4 * ${word} + ${byte}
            IF    ${line} > 96    BREAK
            ${priority}=    Evaluate    (${value} >> (8 * ${byte})) & 0xFF
            IF    ${line} == 30
                Should Be Equal As Integers    ${priority}    0    msg=priorities: the supervisor deadline is not above the critical-section mask
            ELSE
                Should Be True    ${priority} >= 0x10    msg=priorities: interrupt line ${line} is above the critical-section mask
            END
        END
    END

S3b Supervisor Starved By A Critical Section Is Stopped By The Deadline Interrupt
    [Documentation]    Thread-mode code enters a critical section and never leaves it (e.g. a log statement stalled in a
    ...    blocking transport). The supervisor, its tick and the time base are all held off; the deadline interrupt is
    ...    above the mask, so the fault stop still runs: the handler stops the timer and asserts the brake.
    [Tags]    deadline
    Running Fan With An Armed Deadline
    Inject Fault    8
    Wait For Renode Timer Expiry    200    deadline: clock did not stop inside a critical section
    Clock Stopped Within The Deadline Of The Last Feed
    Run Ms    10
    Timer Enable Should Be    False    deadline: the interrupt path did not stop the timer inside a critical section
    IF    ${BRAKE}    Brake Should Be    True    deadline: brake not asserted inside a critical section
    Clock Stays Stopped
    Fault Reset Should Not Have Been Requested

S3b Masked Interrupts Close The Hardware Gate
    [Documentation]    Every interrupt is masked (PRIMASK) and the CPU spins: no handler can run, the gate alone removes
    ...    the fan clock. Critical sections do not get here: they leave the deadline interrupt enabled (test above).
    [Tags]    deadline
    Running Fan With An Armed Deadline
    Inject Fault    7
    Wait For Renode Timer Expiry    200    deadline: clock did not stop with interrupts masked
    Clock Stopped Within The Deadline Of The Last Feed
    Gate Stops Should Be    1
    Timer Enable Should Be    True    deadline: something other than the gate stopped the timer
    Clock Stays Stopped
