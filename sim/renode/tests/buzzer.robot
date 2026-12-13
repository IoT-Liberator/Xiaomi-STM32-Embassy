*** Settings ***
Resource          common.resource
Test Setup        Prepare Link Machine
Test Teardown     Run Keywords    Link Teardown    AND    Model Shadow Should Match Timer    AND    Test Teardown

*** Keywords ***
Set Ok
    [Arguments]    ${siid}    ${piid}    ${value}
    ${code}=    Host Set    ${siid}    ${piid}    ${value}
    Should Be Equal As Integers    ${code}    0    msg=buzzer: ${siid}:${piid} ${value} refused

Sample Buzzer
    [Arguments]    ${duration}    ${step}=10    ${heartbeat}=${True}
    ${samples}=    Evaluate    []
    FOR    ${elapsed}    IN RANGE    0    ${duration}    ${step}
        IF    ${heartbeat}
            Host Run    ${step}    ${step}
        ELSE
            Run Ms    ${step}
        END
        ${on}=    Buzzer Sounding
        Evaluate    $samples.append($on)
    END
    RETURN    ${samples}

Silent Samples
    [Arguments]    ${duration}    ${message}    ${step}=10    ${heartbeat}=${True}
    ${samples}=    Sample Buzzer    ${duration}    ${step}    ${heartbeat}
    Should Not Contain    ${samples}    ${True}    msg=${message}

Press Back And Sample
    [Documentation]    A 100 ms back press, sampled from the press: the panel chirps on the key going down.
    [Arguments]    ${heartbeat}=${True}
    Execute Command    sysbus.gpioPortC.button Press
    ${held}=    Sample Buzzer    100    5    ${heartbeat}
    Execute Command    sysbus.gpioPortC.button Release
    ${after}=    Sample Buzzer    400    5    ${heartbeat}
    ${samples}=    Evaluate    $held + $after
    RETURN    ${samples}

*** Test Cases ***
Silent At Startup And Timer Has The Expected Frequency
    [Tags]    buzzer-start
    ${samples}=    Sample Buzzer    1000    10    ${False}
    Should Not Contain    ${samples}    ${True}    msg=buzzer: sounded at startup
    ${psc}=    Execute Command    sysbus ReadDoubleWord 0x40010428
    ${arr}=    Execute Command    sysbus ReadDoubleWord 0x4001042C
    ${hz}=    Evaluate    56000000 / ((int($psc.strip(), 0) + 1) * (int($arr.strip(), 0) + 1))
    Should Be True    3090 <= $hz <= 3110    msg=buzzer: wrong frequency

A Button Chirps Without A Link And With Buzzer Enabled
    [Tags]    buzzer-chirp
    Run Ms    300
    ${samples}=    Press Back And Sample    ${False}
    ${count}=    Evaluate    sum($samples)
    Should Be True    8 <= $count <= 18    msg=buzzer: offline chirp duration incorrect
    Establish Link
    Set Ok    5    1    true
    ${samples}=    Press Back And Sample
    ${count}=    Evaluate    sum($samples)
    Should Be True    8 <= $count <= 18    msg=buzzer: enabled chirp duration incorrect

Buzzer Setting Suppresses Chirps But Not Presses
    [Tags]    buzzer-setting
    Establish Link
    Set Ok    5    1    false
    ${before}=    Key Counts
    ${samples}=    Press Back And Sample
    Should Not Contain    ${samples}    ${True}    msg=buzzer: chirp despite disabled setting
    ${after}=    Key Counts
    ${events}=    Key Events Between    ${before}    ${after}
    Should Not Be Empty    ${events}    msg=buzzer: the press was not recognised

Update Hold Silences The Panel
    [Documentation]    `down update_fw` cuts a chirp that is sounding and the panel stays silent after it.
    [Tags]    buzzer-update
    [Teardown]    Run Keywords    Link Teardown    AND    Test Teardown
    Establish Link
    Set Ok    5    1    true
    # Hold the next poll unanswered, start a chirp (60 ms), then answer the poll while it sounds.
    Host Silent
    ${now}=    Host Now
    Host Wait Line    get_down    2000    ${now}
    Execute Command    sysbus.gpioPortC.button Press
    ${sounding}=    Set Variable    ${False}
    FOR    ${i}    IN RANGE    20
        Run Ms    2
        ${sounding}=    Buzzer Sounding
        IF    ${sounding}    BREAK
    END
    Should Be True    ${sounding}    msg=buzzer: the press did not chirp
    Host Write Raw    down update_fw
    Run Ms    10
    Silent Samples    30    buzzer: tone during update hold    2    ${False}
    Execute Command    sysbus.gpioPortC.button Release
    Silent Samples    100    buzzer: tone during update hold    10    ${False}
    Execute Command    sysbus.gpioPortC.button Press
    Silent Samples    100    buzzer: tone during update hold    10    ${False}
    Execute Command    sysbus.gpioPortC.button Release
    Silent Samples    400    buzzer: tone during update hold    10    ${False}

The Fan Clock Is Unchanged By Buzzer Requests
    [Tags]    buzzer-fan
    Establish Link
    Wait For Link Clock    1000    2000    buzzer: fan did not start
    Set Ok    5    1    true
    Execute Command    sysbus.gpioPortC.button Press
    Run Ms    100
    Execute Command    sysbus.gpioPortC.button Release
    FOR    ${i}    IN RANGE    50
        Host Run    10
        Clock Should Be    1000
    END
