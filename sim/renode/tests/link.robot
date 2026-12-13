*** Settings ***
Resource          common.resource
Test Tags         link
Test Setup        Prepare Link Machine
Test Teardown     Run Keywords    Link Teardown    AND    Model Shadow Should Match Timer    AND    Test Teardown

*** Keywords ***
Assert Clock Stays Zero
    [Arguments]    ${duration}
    FOR    ${i}    IN RANGE    0    ${duration}    10
        Host Run    10
        ${clock}=    Fan Value    ClockHz
        Should Be Equal As Integers    ${clock}    0    msg=S5: ClockHz running with door open
    END

*** Test Cases ***
MIIO Identity Then Polls
    [Tags]    miio-poll
    Host Wait Line    get_down    4000    0
    ${text}=    Host Text
    Should Contain    ${text}    model zhimi.airpurifier.mb3    msg=miio: model line missing
    Should Not Contain    ${text}    mlink    msg=miio: an mlink offer was sent
    Should Not Contain    ${text}    ${SPACE}91${SPACE}    msg=miio: service 91 before the probe

The Probe Arms Service 91
    [Tags]    miio-probe
    Establish Link
    ${since}=    Host Now
    Host Run    1000
    ${reports}=    Host Lines    properties_changed 91    ${since}
    Should Not Be Empty    ${reports}    msg=probe: no service 91 report after the probe
    ${version}=    Host Get    91    5
    Should Match Regexp    ${version}    ^"\\d+\\.\\d+\\.\\d+\\+[0-9a-f]{8}"$    msg=probe: 91:5 spelling

S5 Commands Are Requests
    [Tags]    S5
    Establish Link
    ${code}=    Host Set    2    5    3
    Should Be Equal As Integers    ${code}    0    msg=S5: manual mode refused
    ${code}=    Host Set    2    4    3
    Should Be Equal As Integers    ${code}    0    msg=S5: level 3 refused
    Wait For Link Clock    1600    1000    S5: ClockHz did not reach 1600
    Host Wait Value    2    4    3    1000
    ${code}=    Host Set    2    4    9
    Should Be Equal As Integers    ${code}    -4005    msg=S5: expected -4005 for level 9
    ${clock}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${clock}    1600    msg=S5: ClockHz changed after invalid level
    # Requests arrive once per poll: alternate levels 1 and 3 for three seconds and count the clock steps.
    ${times}=    Evaluate    []
    ${previous}=    Set Variable    ${clock}
    FOR    ${tick}    IN RANGE    150
        IF    $tick % 5 == 0
            ${level}=    Evaluate    1 if ($tick // 5) % 2 == 0 else 3
            Host Queue    down set_properties 2 4 ${level}
        END
        Host Run    20    10
        ${clock}=    Fan Value    ClockHz
        IF    $clock != $previous    Evaluate    $times.append($tick * 20)
        ${previous}=    Set Variable    ${clock}
    END
    ${max_changes}=    Evaluate    (lambda ts: max([sum(1 for t in ts if start <= t < start + 1000) for start in range(0, 3000, 20)] or [0]))($times)
    ${changes}=    Get Length    ${times}
    Should Be True    ${changes} >= 3    msg=S5: the command burst changed the clock only ${changes} times; the rate-limit check would be vacuous
    Should Be True    ${max_changes} <= 2    msg=S5: rate limit exceeded
    Execute Command    sysbus.gpioPortB.door Press
    Wait For Link Clock    0    50
    Host Queue    down set_properties 2 2 true
    Host Queue    down set_properties 2 4 3
    Assert Clock Stays Zero    500

S4 Host Loss Keeps The Fan Running And The Interlock Alive
    [Tags]    S4    S4-link-loss
    Establish Link
    Host Set    2    5    3
    Host Set    2    4    3
    Wait For Link Clock    1600
    Host Silent
    ${since}=    Host Now
    Host Run    9000
    ${before}=    Fan Value    FgPulses
    Host Run    1000
    ${after}=    Fan Value    FgPulses
    ${clock}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${clock}    1600    msg=S4: ClockHz after host loss
    Should Be True    $after > $before    msg=S4: tach pulses stopped after host loss
    ${reports}=    Host Lines    properties_changed 91    ${since + 3500}
    Should Be Empty    ${reports}    msg=S4: service 91 still reported to a silent host
    Execute Command    sysbus.gpioPortB.door Press
    Wait For Link Clock    0    50    S4: door failed to stop ClockHz
    Execute Command    sysbus.gpioPortB.door Release
    Wait For Link Clock    1600    1050    S4: ClockHz failed to resume

S1 Holds Under Link Garbage
    [Tags]    S1    S4
    Wait For Link Clock    1000
    ${data}=    Evaluate    list(random.Random(0x5133).randbytes(3000))    modules=random
    FOR    ${chunk}    IN RANGE    300
        IF    $chunk == 150
            ${pressed}=    Fan Value    NowVirtualUs
            Execute Command    sysbus.gpioPortB.door Press
        END
        ${part}=    Evaluate    list($data[$chunk*10:($chunk+1)*10])
        FOR    ${byte}    IN    @{part}
            ${hex}=    Evaluate    format($byte, '02x')
            Execute Command    sysbus.usart1 WriteChar 0x${hex}
        END
        Run Ms    1
    END
    ${clock}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${clock}    0    msg=S1: door reaction under link garbage exceeded 50 ms
    ${stopped}=    Fan Value    LastStopVirtualUs
    ${elapsed}=    Evaluate    int($stopped) - int($pressed)
    Should Be True    0 <= ${elapsed} <= 50000    msg=S1: door reaction under link garbage exceeded 50 ms
    Assert Clock Stays Zero    200
    Execute Command    sysbus.gpioPortB.door Release
    # One CR ends whatever line the flood left open.
    Execute Command    sysbus.usart1 WriteChar 0x0d
    Establish Link
    Wait For Link Clock    1000    1100
