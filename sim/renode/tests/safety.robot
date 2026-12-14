*** Settings ***
Resource          common.resource
Test Tags         safety
Test Setup        Prepare Machine
Test Teardown     Run Keywords    Model Shadow Should Match Timer    AND    Brake Order Should Hold    AND    Test Teardown

*** Variables ***
${DEBOUNCE_MS}    50
${GRACE_MS}       1000
${WINDOW_MS}      1000
${BACKOFF_MS}     2000
${MAX_RETRIES}    2
${DEMAND_HZ}      1000

*** Keywords ***
Assert First Stall Stops
    Wait For Clock    ${DEMAND_HZ}    3000
    Wait For Clock    0    2100    S2: stalled clock did not stop
    ${longest}=    Fan Value    LongestRunUs
    Should Be True    ${longest} <= (${GRACE_MS} + ${WINDOW_MS}) * 1000 + 50000

EXTI4 Should Be Disabled
    ${iser}=    Execute Command    sysbus ReadDoubleWord 0xE000E100
    Should Be True    not (int($iser.strip(), 0) & 0x400)    msg=S1: EXTI4 is enabled in the NVIC; the test would not prove the poll path

*** Test Cases ***
Fan Starts With Door Closed
    [Tags]    healthy
    Start Healthy Fan
    ${before}=    Fan Value    FgPulses
    Run Ms    300
    ${after}=    Fan Value    FgPulses
    Should Be True    int($after) > int($before)

S1 Door Open Stops The Clock Within 50 ms
    [Tags]    S1
    Start Healthy Fan
    ${episodes_before}=    Fan Value    RunEpisodes
    ${pressed}=    Fan Value    NowVirtualUs
    Execute Command    sysbus.gpioPortB.door Press
    Run Ms    50
    ${clock}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${clock}    0    msg=S1: clock still running after door open
    ${stopped}=    Fan Value    LastStopVirtualUs
    ${elapsed}=    Evaluate    int($stopped) - int($pressed)
    Log    Door reaction: ${elapsed} us virtual
    Should Be True    0 <= ${elapsed} <= 50000
    ${episodes_after}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${episodes_after}    ${episodes_before}

S1 Door Open At Boot Never Starts
    [Tags]    S1
    Execute Command    sysbus.gpioPortB.door Press
    Run Ms    5000
    ${episodes}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${episodes}    0

S1 Closing Restarts Only After The Debounce And Rate Limit
    [Tags]    S1
    Start Healthy Fan
    Execute Command    sysbus.gpioPortB.door Press
    Wait For Clock    0
    ${before}=    Fan Value    RunEpisodes
    Execute Command    sysbus.gpioPortB.door Release
    Run Ms    49
    ${during}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${during}    ${before}
    Clock Should Be    0
    Wait For Clock    ${DEMAND_HZ}    1000

S2 Stall Stops, Retries Are Bounded, Then Latches
    [Tags]    S2
    ${id}=    Evaluate    uuid.uuid4().hex    modules=uuid
    ${log}=    Join Path    ${TEMPDIR}    safety-${id}.log
    Execute File Command    sysbus.usart2 CreateFileBackend    ${log}    true
    Execute Command    sysbus.fan Stalled true
    FOR    ${attempt}    IN RANGE    3
        Assert First Stall Stops
        IF    ${attempt} < ${MAX_RETRIES}    Run Ms    100
    END
    ${episodes}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${episodes}    3
    Run Ms    10000
    Clock Should Be    0
    ${episodes}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${episodes}    3
    Execute File Command    sysbus.usart2 CloseFileBackend    ${log}
    ${result}=    Run Process    sh    -c    "$1" -e "$2" < "$3"    sh    %{DEFMT_PRINT=defmt-print}    ${ELF}    ${log}
    Should Be Equal As Integers    ${result.rc}    0
    Should Contain    ${result.stdout}    stall=2

S2 Latch Survives The Fault Going Away
    [Tags]    S2
    Execute Command    sysbus.fan Stalled true
    Run Ms    14000
    ${before}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${before}    3
    Execute Command    sysbus.fan Stalled false
    Run Ms    10000
    ${after}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${after}    ${before}
    Clock Should Be    0

S2 Recovers From A Transient Stall
    [Tags]    S2
    Execute Command    sysbus.fan Stalled true
    Assert First Stall Stops
    Execute Command    sysbus.fan Stalled false
    Wait For Clock    ${DEMAND_HZ}    2500
    Run Ms    15000
    Clock Should Be    ${DEMAND_HZ}
    ${episodes}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${episodes}    2

Healthy Fan Runs For 30 s Without A Stop
    [Documentation]    A sustained run with one exact episode proves tach pulses reach the firmware and prevent false stalls.
    [Tags]    healthy
    Start Healthy Fan
    Run Ms    30000
    ${episodes}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${episodes}    1    msg=healthy: unexpected run episodes
    Clock Should Be    ${DEMAND_HZ}

S1 Door Open Is Caught By The Poll Without An Edge Interrupt
    [Documentation]    The door edge is raised but never delivered: EXTI4 is disabled in the NVIC first, so only the 5 ms
    ...    poll can see the open state. The proof does not depend on where in the poll period the door opens.
    [Tags]    S1
    Start Healthy Fan
    # NVIC_ICER0 bit 10 = EXTI4 (the door line). The firmware enables it once at start and never again.
    Execute Command    sysbus WriteDoubleWord 0xE000E180 0x400
    EXTI4 Should Be Disabled
    ${before}=    Fan Value    RunEpisodes
    ${opened}=    Fan Value    NowVirtualUs
    Execute Command    sysbus.gpioPortB.door Press
    Run Ms    50
    Clock Should Be    0
    ${stopped}=    Fan Value    LastStopVirtualUs
    ${elapsed}=    Evaluate    int($stopped) - int($opened)
    Log    Poll-path door reaction: ${elapsed} us virtual
    Should Be True    0 <= ${elapsed} <= 50000    msg=S1: poll path took ${elapsed} us (at most 50 ms allowed)
    # Still disabled, and the edge is still pending in NVIC_ISPR0: the interrupt was raised and never serviced.
    EXTI4 Should Be Disabled
    ${ispr}=    Execute Command    sysbus ReadDoubleWord 0xE000E200
    Should Be True    int($ispr.strip(), 0) & 0x400    msg=S1: the door edge never reached the NVIC; the test would not prove the poll path
    ${after}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${after}    ${before}

S1 Door Open During Backoff And Latch Stays Stopped
    [Tags]    S1    S2
    Execute Command    sysbus.fan Stalled true
    Assert First Stall Stops
    Execute Command    sysbus.gpioPortB.door Press
    Run Ms    3000
    Clock Should Be    0
    ${episodes}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${episodes}    1
    Execute Command    sysbus.gpioPortB.door Release
    Assert First Stall Stops
    Assert First Stall Stops
    ${episodes}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${episodes}    3
    Execute Command    sysbus.gpioPortB.door Press
    Run Ms    100
    Execute Command    sysbus.gpioPortB.door Release
    Run Ms    10000
    Clock Should Be    0
    ${episodes}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${episodes}    3

S7 Unknown Parameters Never Run
    [Tags]    S7    variant-params-unknown
    ${id}=    Evaluate    uuid.uuid4().hex    modules=uuid
    ${log}=    Join Path    ${TEMPDIR}    unknown-params-${id}.log
    Execute File Command    sysbus.usart2 CreateFileBackend    ${log}    true
    Run Ms    10000
    ${episodes}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${episodes}    0
    Clock Should Be    0
    Execute File Command    sysbus.usart2 CloseFileBackend    ${log}
    ${result}=    Run Process    sh    -c    "$1" -e "$2" < "$3"    sh    %{DEFMT_PRINT=defmt-print}    ${ELF}    ${log}
    Should Be Equal As Integers    ${result.rc}    0
    Should Match Regexp    ${result.stdout}    motor: hz=0 inhibit=8 stall=0

S2 Stall After Verified Healthy Running Stops And Retries
    [Documentation]    The healthy episode becomes the first stalled episode; two allowed retries yield three total episodes under R6 and R12. The armed stall window applies after the last tach pulse.
    [Tags]    S2
    Start Healthy Fan
    ${pulses_before}=    Fan Value    FgPulses
    Run Ms    5000
    ${pulses_after}=    Fan Value    FgPulses
    Should Be True    ${pulses_after} > ${pulses_before}
    ${episodes}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${episodes}    1
    ${stimulus}=    Fan Value    NowVirtualUs
    Execute Command    sysbus.fan Stalled true
    Wait For Clock    0    1100    S2: healthy fan did not stop after stall
    ${stopped}=    Fan Value    LastStopVirtualUs
    ${elapsed}=    Evaluate    int($stopped) - int($stimulus)
    Log    Healthy-to-stall reaction: ${elapsed} us virtual
    Should Be True    0 <= ${elapsed} <= (${WINDOW_MS} + 100) * 1000
    Run Ms    12000
    ${episodes}=    Fan Value    RunEpisodes
    ${expected}=    Evaluate    1 + ${MAX_RETRIES}
    Should Be Equal As Integers    ${episodes}    ${expected}
    Clock Should Be    0
    Run Ms    5000
    ${after}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${after}    ${expected}

S2 Noise Pulses While Stopped Do Not Start Or Unlatch The Motor
    [Tags]    S2
    Execute Command    sysbus.fan Stalled true
    Run Ms    14000
    ${before}=    Fan Value    RunEpisodes
    ${expected}=    Evaluate    1 + ${MAX_RETRIES}
    Should Be Equal As Integers    ${before}    ${expected}
    Clock Should Be    0
    Execute Command    sysbus.fan PulseFG 50
    Run Ms    5000
    ${after}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${after}    ${before}
    Clock Should Be    0

S1 Clock-Only Build Never Drives The Brake Line
    [Tags]    variant-clock-only    S1
    Start Healthy Fan
    Execute Command    sysbus.gpioPortB.door Press
    Wait For Clock    0
    Execute Command    sysbus.gpioPortB.door Release
    Wait For Clock    ${DEMAND_HZ}    1000
    ${edges}=    Fan Value    BrakeEdges
    Should Be Equal As Integers    ${edges}    0
    PC2 Mode Should Be    0    S1: clock-only build configured PC2

S1 Door Open Stops The Clock Then Asserts The Brake Within 50 ms
    [Tags]    variant-brake    S1
    Start Healthy Fan
    Brake Should Be    False    S1: brake asserted while running
    ${pressed}=    Fan Value    NowVirtualUs
    Execute Command    sysbus.gpioPortB.door Press
    Run Ms    50
    Clock Should Be    0
    Brake Should Be    True    S1: brake not asserted after door open
    ${stopped}=    Fan Value    LastStopVirtualUs
    ${asserted}=    Fan Value    LastBrakeAssertVirtualUs
    Should Be True    0 <= ${stopped} - ${pressed} <= 50000    msg=S1: clock stop outside window
    Should Be True    0 <= ${asserted} - ${pressed} <= 50000    msg=S1: brake assertion outside window
    Should Be True    ${asserted} >= ${stopped}    msg=S1: brake asserted before clock stopped

S1 Brake Stays Asserted From Boot Until The First Run
    [Tags]    variant-brake    S1
    Execute Command    sysbus.gpioPortB.door Press
    Run Ms    1000
    ${episodes}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${episodes}    0
    Brake Should Be    True    S1: brake released at boot
    ${edges}=    Fan Value    BrakeEdges
    Should Be Equal As Integers    ${edges}    0
    # Low is also the reset level of the line: prove the firmware drives it (push-pull output).
    PC2 Mode Should Be    1    S1: brake line is not driven by the firmware
    Execute Command    sysbus.gpioPortB.door Release
    Wait For Clock    ${DEMAND_HZ}    1000
    Brake Should Be    False    S1: brake still asserted while running
    ${edges}=    Fan Value    BrakeEdges
    Should Be Equal As Integers    ${edges}    1
    ${released}=    Fan Value    LastBrakeReleaseVirtualUs
    ${started}=    Fan Value    LastStartVirtualUs
    Should Be True    ${released} <= ${started}    msg=S1: brake released after clock started

S2 Stall Stop Asserts The Brake
    [Tags]    variant-brake    S2
    Execute Command    sysbus.fan Stalled true
    Assert First Stall Stops
    Brake Should Be    True    S2: brake not asserted after stall
