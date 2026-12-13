*** Settings ***
Documentation     Front-panel gestures of the input specification (ui_3h::input) on the firmware: touch key on
...               I2C3, back button on PC12, filter door on PB. Each row is checked through what the MCU reports
...               (MIIO properties, `event_occured 91 1` to an extended host, the `restore` line).
Resource          common.resource
Test Tags         input
Test Setup        Prepare Link Machine
Test Teardown     Run Keywords    Link Teardown    AND    Test Teardown

*** Keywords ***
Touch
    [Arguments]    ${ms}
    Execute Command    sysbus.i2c3.touch Touched true
    Host Run    ${ms}
    Execute Command    sysbus.i2c3.touch Touched false

Back
    [Arguments]    ${ms}
    Execute Command    sysbus.gpioPortC.button Press
    Host Run    ${ms}
    Execute Command    sysbus.gpioPortC.button Release

Both
    [Arguments]    ${ms}
    Execute Command    sysbus.i2c3.touch Touched true
    Host Run    200
    Execute Command    sysbus.gpioPortC.button Press
    Host Run    ${ms}
    Execute Command    sysbus.gpioPortC.button Release
    Execute Command    sysbus.i2c3.touch Touched false

Should Become
    [Arguments]    ${siid}    ${piid}    ${value}    ${failure}
    ${ok}    ${message}=    Run Keyword And Ignore Error    Host Wait Value    ${siid}    ${piid}    ${value}    1500
    IF    $ok != 'PASS'    Fail    ${failure}: ${message}

Never Was
    [Documentation]    `siid piid` was not `value` in any report or read since `since`, nor after 600 ms more.
    [Arguments]    ${siid}    ${piid}    ${value}    ${since}    ${failure}
    Host Run    600
    Host Get    ${siid}    ${piid}
    ${values}=    Host History    ${siid}    ${piid}    ${since}
    Should Not Contain    ${values}    ${value}    msg=${failure}

Set Ok
    [Arguments]    ${siid}    ${piid}    ${value}
    ${code}=    Host Set    ${siid}    ${piid}    ${value}
    Should Be Equal As Integers    ${code}    0    msg=input: ${siid}:${piid} ${value} refused

Seed Filter Use
    [Arguments]    ${use}
    FOR    ${offset}    ${value}    IN    ${0x0244}    ${use}    ${0x0298}    ${3500}
        FOR    ${i}    IN RANGE    4
            ${address}=    Evaluate    $offset + $i
            ${byte}=    Evaluate    ($value >> (8 * $i)) & 255
            Execute Command    sysbus.i2c1.nv Poke ${address} ${byte}
        END
    END

*** Test Cases ***
Row 1 A Short Touch Is The Next Mode
    Establish Link
    Touch    200
    Should Become    2    5    1    input: short touch did not move Auto to Sleep

Row 2 A Touch Held Three Seconds Switches Power
    Establish Link
    ${since}=    Host Now
    Touch    2000
    Never Was    2    2    false    ${since}    input: power switched before three seconds
    Touch    3300
    Should Become    2    2    false    input: touch held 3 s did not switch power off

Row 3 A Short Back Press Is The Next Brightness
    Establish Link
    Back    150
    Should Become    6    1    1    input: short back press did not dim

Row 4 The Back Button Held Four Seconds Switches Sound
    Establish Link
    Back    4000
    Should Become    5    1    false    input: back held 4 s did not switch sound off

Rows 6 And 7 Both Keys Five Seconds Unlock The Child Lock
    Establish Link
    Set Ok    7    1    true
    Should Become    7    1    true    input: child lock not set
    ${since}=    Host Now
    Touch    200
    Never Was    2    5    1    ${since}    input: the child lock let a touch change the mode
    ${since}=    Host Now
    Both    6000
    Should Become    7    1    false    input: both keys 5 s did not unlock
    Host Wait Event    91    1    1500    ${since}

Row 8 Both Keys Fifteen Seconds Restore The Defaults
    Establish Link
    Set Ok    2    5    1
    Should Become    2    5    1    input: mode not set
    Back    150
    Should Become    6    1    1    input: brightness not set
    ${since}=    Host Now
    Both    15500
    Should Become    2    5    0    input: factory reset did not restore the mode
    Should Become    6    1    0    input: factory reset did not restore the brightness
    Host Wait Line    restore    3000    ${since}
    # Passing the 5 s mark on the way does not ask for pairing.
    ${pairing}=    Host Events    91    1    ${since}
    Should Be Empty    ${pairing}    msg=input: a factory reset also asked the host to pair

Row 9 Door Open Back Five Seconds And A Tap Reset The Filter
    Seed Filter Use    ${6300000}
    Establish Link
    ${since}=    Host Now
    Execute Command    sysbus.gpioPortB.door Press
    Host Run    300
    Back    5300
    Host Run    500
    Touch    150
    Host Run    3000
    Should Become    4    3    100    input: filter life not reset after the confirming tap
    Should Become    4    5    0    input: filter hours not reset after the confirming tap

A Filter Reset Without The Tap Does Nothing
    Seed Filter Use    ${6300000}
    Establish Link
    ${since}=    Host Now
    Execute Command    sysbus.gpioPortB.door Press
    Host Run    300
    Back    5300
    Never Was    4    3    100    ${since}    input: filter reset without confirmation
    Host Run    6400
    Never Was    4    3    100    ${since}    input: filter reset without confirmation

To A Stock Host Both Keys Five Seconds Send Restore
    [Documentation]    A host that never probed service 91 gets the stock `restore` line instead of the event.
    Host Wait Line    get_down    4000    0
    ${since}=    Host Now
    Both    6000
    Host Wait Line    restore    3000    ${since}
    ${pairing}=    Host Events    91    1    ${since}
    Should Be Empty    ${pairing}    msg=input: an unprobed host got event 91 1
