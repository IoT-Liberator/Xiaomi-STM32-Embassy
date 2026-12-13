*** Settings ***
Resource          common.resource
Test Tags         climate
Test Setup        Prepare Link Machine
Test Teardown     Run Keywords    Link Teardown    AND    Model Shadow Should Match Timer    AND    Test Teardown

*** Keywords ***
Th Value
    [Arguments]    ${property}
    ${text}=    Execute Command    sysbus.i2c1.th ${property}
    ${value}=    Evaluate    int($text.strip(), 0)
    RETURN    ${value}

Climate Now
    [Documentation]    3:8 and 3:7 as the host reads them, as text (a code when there is no value).
    ${temp}=    Host Get    3    8
    ${rh}=    Host Get    3    7
    RETURN    ${temp}    ${rh}

Expected Climate
    [Arguments]    ${temp}    ${rh}
    ${t}=    Evaluate    ('-' if int($temp) < 0 else '') + '%d.%d' % divmod(abs(int($temp)), 10)
    ${h}=    Evaluate    str(min((int($rh) + 5) // 10, 100))
    RETURN    ${t}    ${h}

Wait For Climate
    [Documentation]    3:8 reads ${temp} tenths of °C and 3:7 the rounded percent of ${rh} per mille.
    [Arguments]    ${temp}    ${rh}    ${limit}    ${failure}
    ${t}    ${h}=    Expected Climate    ${temp}    ${rh}
    FOR    ${elapsed}    IN RANGE    0    ${limit}    300
        ${now_t}    ${now_h}=    Climate Now
        IF    str($now_t) == $t and str($now_h) == $h    RETURN
        Host Run    100
    END
    Fail    ${failure} (3:8 ${now_t}, 3:7 ${now_h})

Climate State
    [Documentation]    Whether 3:7 and 3:8 have no value, and whether bit 3 (8) of 91:3 is set.
    ${now_t}    ${now_h}=    Climate Now
    ${null}=    Evaluate    str($now_t) == '-4004' and str($now_h) == '-4004'
    ${mask}=    Host Get    91    3
    ${fault}=    Evaluate    bool(int($mask) & 8)
    RETURN    ${null}    ${fault}

Wait For Climate Fault
    [Arguments]    ${active}    ${limit}
    FOR    ${elapsed}    IN RANGE    0    ${limit}    300
        ${null}    ${fault}=    Climate State
        IF    $null == ${active} and $fault == ${active}    RETURN
        Host Run    100
    END
    IF    ${active} and not $null    Fail    stale: reading kept after the sensor went silent
    IF    not ${active} and $null    Fail    climate: reading not reported
    Fail    fault: 91:3 bit 3 is ${fault}

Climate Stays
    [Arguments]    ${null}    ${fault}    ${duration}    ${failure}
    FOR    ${elapsed}    IN RANGE    0    ${duration}    300
        ${now_null}    ${now_fault}=    Climate State
        Should Be True    $now_null == ${null} and $now_fault == ${fault}    msg=${failure}
        Host Run    100
    END

*** Test Cases ***
Air Telemetry Carries Temperature And Humidity
    Execute Command    sysbus.i2c1.th TemperatureDeciC 234
    Execute Command    sysbus.i2c1.th HumidityPermille 456
    Establish Link
    Wait For Climate    234    456    5000    climate: reading not reported
    Execute Command    sysbus.i2c1.th TemperatureDeciC -57
    Execute Command    sysbus.i2c1.th HumidityPermille 801
    Wait For Climate    -57    801    4000    climate: reading not reported
    ${starts}=    Th Value    StartCommands
    ${unknown}=    Th Value    UnknownCommands
    Should Be Equal As Integers    ${starts}    1    msg=climate: unexpected start count
    Should Be Equal As Integers    ${unknown}    0    msg=climate: unknown command

Corrupt Frames Are Never Reported
    [Tags]    th-crc
    Execute Command    sysbus.i2c1.th TemperatureDeciC 234
    Establish Link
    Wait For Climate    234    400    5000    climate: reading not reported
    Execute Command    sysbus.i2c1.th CorruptCrc true
    Execute Command    sysbus.i2c1.th TemperatureDeciC 300
    Execute Command    sysbus.i2c1.th HumidityPermille 500
    # Until the reading goes stale every Air record still carries the last valid pair: nothing that
    # arrived with a bad CRC is published, whatever its value.
    FOR    ${elapsed}    IN RANGE    0    3000    300
        ${t}    ${h}=    Climate Now
        Should Be True    str($t) in ('23.4', '-4004') and str($h) in ('40', '-4004')    msg=crc: corrupt reading reported (${t}, ${h})
        Host Run    100
    END
    ${read}=    Th Value    FramesRead
    Should Be True    ${read} >= 3    msg=crc: the sensor was not read while corrupt

A Silent Sensor Is Reported As No Reading And As A Fault
    [Tags]    th-stale    th-fault
    Establish Link
    Wait For Climate    215    400    5000    climate: reading not reported
    ${clock}=    Fan Value    ClockHz
    Execute Command    sysbus.i2c1.th Silent true
    Wait For Climate Fault    ${True}    8000
    Climate Stays    ${True}    ${True}    1500    stale: the no-reading state did not hold
    ${after}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${clock}    ${after}    msg=climate: fan clock changed
    Execute Command    sysbus.i2c1.th Silent false
    Wait For Climate Fault    ${False}    6000
    Climate Stays    ${False}    ${False}    1500    climate: recovery did not hold

A Sensor That Never Answers Is A Fault From Boot
    [Tags]    th-fault
    Execute Command    sysbus.i2c1.th Silent true
    Establish Link
    Wait For Climate Fault    ${True}    8000
    Climate Stays    ${True}    ${True}    1500    stale: the no-reading state did not hold

Measurement Is Restarted After The Sensor Loses Its Mode
    [Tags]    th-restart
    Establish Link
    Wait For Climate    215    400    5000    climate: reading not reported
    Execute Command    sysbus.i2c1.th LoseMode
    Execute Command    sysbus.i2c1.th TemperatureDeciC 250
    Wait For Climate    250    400    10000    restart: readings did not resume
    ${starts}=    Th Value    StartCommands
    Should Be Equal As Integers    ${starts}    2    msg=restart: unexpected start count
