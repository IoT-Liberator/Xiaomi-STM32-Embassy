*** Settings ***
Resource          common.resource
Test Setup        Prepare Link Machine
Test Teardown     Run Keywords    Link Teardown    AND    Model Shadow Should Match Timer    AND    Test Teardown

*** Test Cases ***
A Short Press Is Reported Once
    Establish Link
    Execute Command    sysbus.gpioPortC.button Press
    Run Ms    100
    Execute Command    sysbus.gpioPortC.button Release
    ${events}=    Observe Buttons    300
    Should Not Be Empty    ${events}    msg=button: press missing
    Length Should Be    ${events}    1    msg=button: press reported more than once
    Button Should Be Press    ${events}[0]

A Long Press Is Reported While Held And Not Again On Release
    [Tags]    button-long
    Establish Link
    Execute Command    sysbus.gpioPortC.button Press
    ${events}=    Observe Buttons    1800
    Length Should Be    ${events}    1    msg=button: long press missing
    Should Be Equal As Integers    ${events}[0][id]    1    msg=button: long press missing
    Should Be Equal    ${events}[0][action]    LongPress    msg=button: long press missing
    Execute Command    sysbus.gpioPortC.button Release
    ${events}=    Observe Buttons    400
    Should Be Empty    ${events}    msg=button: press after long press

A Bounce Shorter Than The Debounce Time Is Ignored
    [Tags]    button-debounce
    Establish Link
    ${all}=    Evaluate    []
    FOR    ${i}    IN RANGE    5
        Execute Command    sysbus.gpioPortC.button Press
        Run Ms    12
        Execute Command    sysbus.gpioPortC.button Release
        ${events}=    Observe Buttons    200
        Evaluate    $all.extend($events)
    END
    Should Be Empty    ${all}    msg=button: bounce reported

A Button Held At Start Reports Nothing For That Press
    [Tags]    button-start
    Execute Command    sysbus.gpioPortC.button Press
    ${initial}=    Key Counts
    Establish Link
    ${events}=    Observe Buttons    2500
    Execute Command    sysbus.gpioPortC.button Release
    ${more}=    Observe Buttons    400
    ${after}=    Key Counts
    Should Be Equal    ${after}    ${initial}    msg=button: start-up press reported
    Execute Command    sysbus.gpioPortC.button Press
    Run Ms    100
    Execute Command    sysbus.gpioPortC.button Release
    ${events}=    Observe Buttons    400
    Length Should Be    ${events}    1    msg=button: press missing
    Button Should Be Press    ${events}[0]

The Fan Is Not Affected By The Button
    Establish Link
    Wait For Link Clock    1000    2000    button: fan changed
    ${before}=    Fan Value    ClockHz
    Execute Command    sysbus.gpioPortC.button Press
    Run Ms    100
    ${short_held}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${short_held}    ${before}    msg=button: fan changed
    Execute Command    sysbus.gpioPortC.button Release
    ${events}=    Observe Buttons    400
    ${short}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${short}    ${before}    msg=button: fan changed
    Execute Command    sysbus.gpioPortC.button Press
    ${events}=    Observe Buttons    1800
    ${long_held}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${long_held}    ${before}    msg=button: fan changed
    Execute Command    sysbus.gpioPortC.button Release
    ${events}=    Observe Buttons    400
    ${long}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${long}    ${before}    msg=button: fan changed

Thread-Mode Timers Survive A Compare Value Of Zero
    [Documentation]    Renode 1.16.1 never matches a timer compare value of 0 (SIMULATION.md). The first half
    ...    shows the defect with the repair model switched off (no link traffic in it: a newly scheduled
    ...    timer would program a new alarm); the second half shows the repair.
    Establish Link
    # A poll left unanswered: the link waits a whole second for the answer and sends nothing.
    Host Run    500
    Host Silent
    ${now}=    Host Now
    Host Wait Line    get_down    1000    ${now}
    Run Ms    30
    # Particle frames wake the link task too; keep them out of the first half.
    Execute Command    sysbus.pms Enabled false
    Execute Command    sysbus.timefix Enabled false
    Execute Command    sysbus WriteDoubleWord 0x40000038 0
    Execute Command    sysbus.gpioPortC.button Press
    Run Ms    150
    # The button is polled every 10 ms: a working alarm queue would have programmed other values by now.
    ${compare}=    Execute Command    sysbus ReadDoubleWord 0x40000038
    Should Be Equal As Integers    ${compare.strip()}    0    msg=timer model: a compare value of 0 matched, the repair model may be obsolete
    Execute Command    sysbus.timefix Enabled true
    Execute Command    sysbus.pms Enabled true
    Host Silent    False
    Run Ms    100
    ${repairs}=    Execute Command    sysbus.timefix Repairs
    Should Be True    int($repairs.strip(), 0) >= 1    msg=timer model: no repair recorded
    Execute Command    sysbus.gpioPortC.button Release
    ${events}=    Observe Buttons    300
    Length Should Be    ${events}    1    msg=timer model: timers did not resume
    Button Should Be Press    ${events}[0]

*** Keywords ***
Observe Buttons
    [Arguments]    ${duration}
    ${events}=    Observe Keys    ${duration}
    RETURN    ${events}

Button Should Be Press
    [Arguments]    ${event}
    Should Be Equal As Integers    ${event}[id]    1    msg=button: press missing
    Should Be Equal    ${event}[action]    Press    msg=button: press missing
