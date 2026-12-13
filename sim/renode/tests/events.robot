*** Settings ***
Documentation     Door and fault events on MIIO: the stock event 9:2 for a door opened while the purifier is on,
...               the door level at 15:5, and the motor faults in the service 91 fault mask (91:3, bit 0 stall,
...               bit 1 latched; MIIO_EXTENSIONS.md).
Resource          common.resource
Test Tags         events
Test Setup        Prepare Link Machine
Test Teardown     Run Keywords    Link Teardown    AND    Model Shadow Should Match Timer    AND    Test Teardown

*** Test Cases ***
Door Event Is Reported And The Level Follows
    [Tags]    events-door
    Establish Link
    ${since}=    Host Now
    Execute Command    sysbus.gpioPortB.door Press
    Host Wait Event    9    2    400    ${since}
    Host Wait Value    15    5    true    1000
    Execute Command    sysbus.gpioPortB.door Release
    Host Wait Value    15    5    false    1000
    Host Run    600
    ${events}=    Host Events    9    2    ${since}
    Length Should Be    ${events}    1    msg=events-door: one opening, one event

A Door Opening Shorter Than The Link Poll Is Still Reported
    [Documentation]    The door opens and closes again within 3 ms, far less than the 200 ms poll. The supervisor
    ...    stops the fan at once; the host must still get the opening.
    [Tags]    events-pulse
    Establish Link
    Wait For Link Clock    1000    2000    events-pulse: fan did not start
    ${since}=    Host Now
    Execute Command    sysbus.gpioPortB.door Press
    Run Ms    3
    Execute Command    sysbus.gpioPortB.door Release
    Run Ms    5
    ${clock}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${clock}    0    msg=events-pulse: the supervisor did not stop the fan for the short opening
    Host Wait Event    9    2    400    ${since}

A Sustained Opening Is Reported Exactly Once
    [Documentation]    The door stays open across many supervisor steps and polls, then closes: one event.
    [Tags]    events-pulse
    Establish Link
    ${since}=    Host Now
    Execute Command    sysbus.gpioPortB.door Press
    Host Wait Event    9    2    400    ${since}
    Host Run    1200
    Execute Command    sysbus.gpioPortB.door Release
    Host Run    1200
    ${events}=    Host Events    9    2    ${since}
    Length Should Be    ${events}    1    msg=events-once: the opening was reported more than once

No Event For A Door Already Open At Link Up
    Execute Command    sysbus.gpioPortB.door Press
    Establish Link
    Host Run    1000
    ${events}=    Host Events    9    2
    Should Be Empty    ${events}    msg=events: unexpected initial door event
    ${open}=    Host Get    15    5
    Should Be Equal    ${open}    true    msg=events: 15:5 does not show the open door

An Unanswered Door Event Is Sent Three Times At Most
    [Documentation]    Stock gives an event three tries (EVENT_TRIES); the door level stays readable at 15:5.
    Establish Link
    Host Answer Event    9    2    none
    ${since}=    Host Now
    Execute Command    sysbus.gpioPortB.door Press
    Host Run    6000
    ${events}=    Host Events    9    2    ${since}
    Length Should Be    ${events}    3    msg=events: expected three tries of an unanswered event
    ${open}=    Host Get    15    5
    Should Be Equal    ${open}    true    msg=events: 15:5 does not show the open door

Stall Fault Reaches The Fault Mask
    [Documentation]    The supervisor's stall backoff and latch are bits 0 and 1 of 91:3; entering the latch clears
    ...    the backoff bit.
    Establish Link
    Wait For Link Clock    1000    2000    events: fan did not start
    Host Run    300
    ${since}=    Host Now
    Execute Command    sysbus.fan Stalled true
    Host Run    15000
    ${masks}=    Host History    91    3    ${since}
    ${stall}=    Evaluate    [m for m in $masks if int(m) & 1]
    ${latch}=    Evaluate    [m for m in $masks if int(m) & 2]
    Should Not Be Empty    ${stall}    msg=events: stall bit missing from 91:3
    Should Not Be Empty    ${latch}    msg=events: latch bit missing from 91:3
    ${last}=    Evaluate    int($masks[-1]) & 3
    Should Be Equal As Integers    ${last}    2    msg=events: the latch did not clear the stall bit
