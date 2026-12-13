*** Settings ***
Resource          common.resource
Test Setup        Prepare Link Machine
Test Teardown     Run Keywords    Link Teardown    AND    Model Shadow Should Match Timer    AND    Test Teardown

*** Test Cases ***
A Short Touch Is Reported Once As Key 0
    Establish Link
    Execute Command    sysbus.i2c3.touch Touched true
    Run Ms    200
    Execute Command    sysbus.i2c3.touch Touched false
    ${events}=    Observe Keys    400
    Length Should Be    ${events}    1    msg=touch: press missing or repeated
    Should Be Equal As Integers    ${events}[0][id]    0    msg=touch: wrong key
    Should Be Equal    ${events}[0][action]    Press    msg=touch: not a short press

A Touch Held Two Seconds Is A Long Press
    Establish Link
    Execute Command    sysbus.i2c3.touch Touched true
    ${events}=    Observe Keys    1500
    Should Be Empty    ${events}    msg=touch: long press before two seconds
    ${events}=    Observe Keys    800
    Length Should Be    ${events}    1    msg=touch: long press missing
    Should Be Equal As Integers    ${events}[0][id]    0    msg=touch: wrong key
    Should Be Equal    ${events}[0][action]    LongPress    msg=touch: not a long press
    Execute Command    sysbus.i2c3.touch Touched false
    ${events}=    Observe Keys    400
    Should Be Empty    ${events}    msg=touch: press after long press

The Status Register Is Read Only When The Controller Signals
    Establish Link
    ${before}=    Execute Command    sysbus.i2c3.touch StatusReads
    ${events}=    Observe Keys    1000
    ${after}=    Execute Command    sysbus.i2c3.touch StatusReads
    Should Be Equal As Integers    ${after.strip()}    ${before.strip()}    msg=touch: bus polled without a touch
