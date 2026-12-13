*** Settings ***
Resource          common.resource
Test Tags         pm
Test Setup        Prepare Link Machine
Test Teardown     Run Keywords    Link Teardown    AND    Model Shadow Should Match Timer    AND    Test Teardown

*** Keywords ***
Wait For Air
    [Documentation]    3:6 reads ${value} within ${limit} ms (the host has probed service 91: up to 1000).
    [Arguments]    ${value}    ${limit}    ${failure}
    ${ok}    ${message}=    Run Keyword And Ignore Error    Host Wait Value    3    6    ${value}    ${limit}
    IF    $ok != 'PASS'    Fail    ${failure}: ${message}

Wait For Stale Clock And Air
    [Documentation]    The no-reading speed and 3:6 without a value (-4004).
    [Arguments]    ${limit}
    ${air_seen}=    Set Variable    ${False}
    ${clock_seen}=    Set Variable    ${False}
    FOR    ${elapsed}    IN RANGE    0    ${limit}    200
        ${clock}=    Fan Value    ClockHz
        ${clock_seen}=    Evaluate    $clock_seen or int($clock) == 1000
        ${pm}=    Host Get    3    6
        ${air_seen}=    Evaluate    $air_seen or str($pm) == '-4004'
        IF    $clock_seen and $air_seen    RETURN
        Host Run    100
    END
    Should Be True    $clock_seen    msg=stale: no-reading speed not reached
    Fail    stale: 3:6 still has a value

Clock Stays
    [Arguments]    ${expected}    ${duration}    ${failure}
    FOR    ${elapsed}    IN RANGE    0    ${duration}    50
        Host Run    50
        ${clock}=    Fan Value    ClockHz
        # A stopped clock must be exactly 0; the 1 Hz allowance is only for the integer timer divider.
        Should Be True    (int($clock) == 0) if int($expected) == 0 else (int($clock) > 0 and abs(int($clock) - int($expected)) <= 1)    msg=${failure} (clock ${clock})
    END

Wait For Clock Near
    [Documentation]    The timer divider is an integer, so a speed can be generated a fraction of a hertz off. For running speeds only: it never matches a stopped clock.
    [Arguments]    ${expected}    ${max_ms}    ${failure}
    FOR    ${index}    IN RANGE    0    ${max_ms}    10
        Host Run    10
        ${clock}=    Fan Value    ClockHz
        IF    int($clock) > 0 and abs(int($clock) - int($expected)) <= 1    RETURN
    END
    Fail    ${failure}

Wait For Mask Bit
    [Arguments]    ${bit}    ${expected}    ${limit}    ${failure}
    FOR    ${elapsed}    IN RANGE    0    ${limit}    200
        ${mask}=    Host Get    91    3
        IF    (int($mask) & int($bit)) == int($expected)    RETURN
        Host Run    100
    END
    Fail    ${failure}

*** Test Cases ***
# The model sends header 0x42 by default, whose raw field the firmware reports after the v17
# correction 0.38·raw / (0.62 + 0.0003·raw). Raw values below are chosen for the reported value in
# the comment next to them; 0x43 and 0x44 frames are reported raw.
PM Reading Reaches Air Telemetry
    Establish Link
    # Model default raw 86 → 50.
    Wait For Air    ${50}    2500    telemetry: initial Air reading missing
    # Raw 63 → 37.
    Execute Command    sysbus.pms Pm25 63
    Wait For Air    ${37}    2500    telemetry: PM 37 missing

Header 0x42 Readings Are Corrected Over The Whole Range
    Establish Link
    Execute Command    sysbus.pms Pm25 2300
    Wait For Air    ${667}    2500    correction: raw 2300 not reported as 667
    Execute Command    sysbus.pms Pm25 20000
    Wait For Air    ${999}    2500    correction: raw 20000 not capped at 999
    Execute Command    sysbus.pms Pm25 1
    Wait For Air    ${1}    2500    correction: raw 1 not reported as 1
    Execute Command    sysbus.pms Header 0x43
    Execute Command    sysbus.pms Pm25 300
    Wait For Air    ${300}    2500    correction: header 0x43 was corrected

Auto Mode Follows PM2.5 Steps
    # Raw → reported: 10 → 6, 61 → 36, 131 → 75, 132 → 76, 300 → 160, 0 → 0.
    FOR    ${value}    ${speed}    IN    10    600    61    1000    131    1000    132    1600    300    2400    0    600
        Execute Command    sysbus.pms Pm25 ${value}
        # Wait for at least a full frame even if the current clock already equals the expected speed.
        Host Run    1100
        Wait For Clock Near    ${speed}    1900    auto: wrong clock for PM ${value}
    END

Corrupt Frames Are Ignored
    [Tags]    pm-checksum
    Establish Link
    Execute Command    sysbus.pms Pm25 10
    Wait For Clock Near    600    3000    checksum: initial speed not reached
    ${since}=    Host Now
    Execute Command    sysbus.pms CorruptChecksum true
    Execute Command    sysbus.pms Pm25 300
    FOR    ${i}    IN RANGE    60
        Host Run    50
        ${clock}=    Fan Value    ClockHz
        Should Be True    abs(int($clock) - 600) <= 1    msg=checksum: clock changed on corrupt frames
    END
    ${values}=    Host History    3    6    ${since}
    Should Not Contain    ${values}    160    msg=checksum: corrupt PM appeared in 3:6
    Execute Command    sysbus.pms CorruptChecksum false
    Wait For Clock Near    2400    3000    checksum: valid reading did not recover

Sensor Silence Falls Back To The No-Reading Speed
    [Tags]    pm-stale
    Establish Link
    Execute Command    sysbus.pms Pm25 300
    Wait For Clock Near    2400    3000    stale: initial speed not reached
    Execute Command    sysbus.pms Enabled false
    FOR    ${i}    IN RANGE    7
        Clock Stays    2400    500    stale: reading expired too early
    END
    Wait For Stale Clock And Air    3000
    Execute Command    sysbus.pms Enabled true
    Wait For Clock Near    2400    3000    stale: sensor did not recover

Parser Resynchronises After Garbage And A Truncated Frame
    Execute Command    sysbus.pms Pm25 10
    Wait For Clock Near    600    3000    parser: initial speed not reached
    Execute Command    sysbus.pms SendGarbage 7
    Execute Command    sysbus.pms SendTruncatedFrame 20
    # Raw 217 → 120.
    Execute Command    sysbus.pms Pm25 217
    Wait For Clock Near    2400    3500    parser: did not resynchronise

All Three Header Kinds Are Accepted
    Execute Command    sysbus.pms Header 0x43
    Execute Command    sysbus.pms Pm25 80
    Wait For Clock Near    1600    3000    headers: 0x43 was not accepted
    Execute Command    sysbus.pms Header 0x44
    Execute Command    sysbus.pms Pm25 10
    Wait For Clock Near    600    3000    headers: 0x44 was not accepted

Manual Mode Ignores PM2.5
    Establish Link
    ${code}=    Host Set    2    5    3
    Should Be Equal As Integers    ${code}    0    msg=manual: mode refused
    ${code}=    Host Set    2    4    1
    Should Be Equal As Integers    ${code}    0    msg=manual: level refused
    Wait For Clock Near    600    3000    manual: manual speed not reached
    Execute Command    sysbus.pms Pm25 300
    Clock Stays    600    2500    manual: PM changed manual speed

S1 Holds At Any PM Level And Under A Sensor Flood
    Execute Command    sysbus.pms Pm25 300
    Wait For Clock Near    2400    3000    S1 PM: initial speed not reached
    Execute Command    sysbus.pms PeriodMs 32
    ${pressed}=    Fan Value    NowVirtualUs
    Execute Command    sysbus.gpioPortB.door Press
    Run Ms    50
    ${clock}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${clock}    0    msg=S1 PM: door did not stop clock within 50 ms
    ${stopped}=    Fan Value    LastStopVirtualUs
    ${elapsed}=    Evaluate    int($stopped) - int($pressed)
    Should Be True    0 <= ${elapsed} <= 50000    msg=S1 PM: door stop exceeded 50 ms
    Execute Command    sysbus.pms Pm25 10
    Clock Stays    0    1000    S1 PM: clock ran with door open
    Execute Command    sysbus.pms Pm25 217
    Clock Stays    0    1000    S1 PM: clock ran with door open

Auto Hysteresis Holds The Step Inside The Band
    [Tags]    pm-hysteresis
    # Raw → reported: 132 → 76, 123 → 71, 121 → 70, 131 → 75.
    Execute Command    sysbus.pms Pm25 132
    Wait For Clock Near    1600    3000    pm-hysteresis: upper step missing
    Execute Command    sysbus.pms Pm25 123
    Host Run    1100
    Clock Stays    1600    2200    pm-hysteresis: step left inside the band
    Execute Command    sysbus.pms Pm25 121
    Wait For Clock Near    1000    3000    pm-hysteresis: lower step missing
    Execute Command    sysbus.pms Pm25 131
    Host Run    1100
    Clock Stays    1000    2200    pm-hysteresis: rising inside band changed step

Sensor Silence Raises And Clears The PM Sensor Fault
    [Documentation]    Bit 2 of the service 91 fault mask (91:3).
    Establish Link
    Wait For Air    ${50}    2500    pm-fault: initial reading missing
    ${mask}=    Host Get    91    3
    Should Be Equal As Integers    ${{ int($mask) & 4 }}    0    msg=pm-fault: fault set with the sensor flowing
    Host Run    1200
    ${mask}=    Host Get    91    3
    Should Be Equal As Integers    ${{ int($mask) & 4 }}    0    msg=pm-fault: fault with sensor flowing
    Execute Command    sysbus.pms Enabled false
    Wait For Mask Bit    4    4    7500    pm-fault: raised fault missing from 91:3
    Execute Command    sysbus.pms Enabled true
    Wait For Mask Bit    4    0    3500    pm-fault: fault not cleared in 91:3
