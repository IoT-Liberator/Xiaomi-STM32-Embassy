*** Settings ***
Documentation     OLED panel on SPI2 (drv-ssd1327, app-3h oled task, ui-3h screens). Frames that do not depend
...               on sensor readings are compared with the goldens of sim/renode/golden/ui/ pixel for pixel.
Resource          common.resource
Library           ${CURDIR}/OledFrame.py
Test Setup        Prepare Link Machine
Test Teardown     Run Keywords    Link Teardown    AND    Test Teardown

*** Keywords ***
Oled
    [Arguments]    ${property}
    ${text}=    Execute Command    sysbus.spi2.oled ${property}
    RETURN    ${text.strip()}

Oled Int
    [Arguments]    ${property}
    ${text}=    Oled    ${property}
    ${value}=    Evaluate    int($text, 0)
    RETURN    ${value}

Pin Level
    [Arguments]    ${port}    ${pin}
    ${odr}=    Execute Command    sysbus ReadDoubleWord ${{ hex(int($port, 0) + 0x14) }}
    RETURN    ${{ (int($odr.strip(), 0) >> ${pin}) & 1 }}

Wait For Oled
    [Arguments]    ${on}    ${contrast}    ${failure}
    FOR    ${i}    IN RANGE    50
        Host Run    20
        ${now_on}=    Oled    On
        ${now_contrast}=    Oled Int    Contrast
        IF    '${now_on}' == '${on}' and (not ${on} or ${now_contrast} == ${contrast})    RETURN
    END
    Fail    ${failure} (on ${now_on}, contrast ${now_contrast})

Snapshot
    [Arguments]    ${name}
    ${id}=    Evaluate    uuid.uuid4().hex    modules=uuid
    ${path}=    Set Variable    ${TEMPDIR}/oled-${id}-${name}.bin
    Execute File Command    sysbus.spi2.oled Snapshot    ${path}
    RETURN    ${path}

Set Ok
    [Documentation]    A MIIO write that must be taken.
    [Arguments]    ${siid}    ${piid}    ${value}
    ${code}=    Host Set    ${siid}    ${piid}    ${value}
    Should Be Equal As Integers    ${code}    0    msg=display: ${siid}:${piid} ${value} refused

*** Test Cases ***
Panel Starts Like Stock And Shows The Boot Screen
    [Tags]    display-start
    Run Ms    300
    ${reset}=    Pin Level    0x40020800    6
    Should Be Equal As Integers    ${reset}    1    msg=display: reset not released
    ${cs}=    Pin Level    0x40020400    12
    Should Be Equal As Integers    ${cs}    1    msg=display: chip select left active
    ${on}=    Oled    On
    Should Be Equal    ${on}    True    msg=display: panel not switched on
    ${contrast}=    Oled Int    Contrast
    Should Be Equal As Integers    ${contrast}    0x80    msg=display: bright contrast differs from stock
    FOR    ${property}    ${expected}    IN
    ...    Remap    0x42
    ...    StartLine    0
    ...    Offset    0x60
    ...    Mux    0x5F
    ...    ColStart    0
    ...    ColEnd    63
    ...    RowStart    0
    ...    RowEnd    95
    ...    UnknownCommands    0
        ${value}=    Oled Int    ${property}
        Should Be Equal As Integers    ${value}    ${expected}    msg=display: ${property} is ${value}
    END
    ${data}=    Oled Int    DataBytes
    # The black frame of the driver's start-up, then the boot screen; nothing more while it stays.
    Should Be Equal As Integers    ${data}    12288    msg=display: two full frames expected after start
    ${boot}=    Snapshot    boot
    Frame Should Match Golden    ${boot}    boot
    # The boot screen gives way to the main screen after 2 s.
    Run Ms    2000
    ${main}=    Snapshot    main
    Frames Should Differ    ${boot}    ${main}
    ${lit}=    Frame Lit Pixels    ${main}
    Should Be True    ${lit} > 200    msg=display: main screen almost empty (${lit} lit pixels)

Panel Follows Brightness And Power
    [Tags]    display-brightness
    Establish Link
    # The boot screen holds the panel for its first 2 s.
    Host Run    2000
    Wait For Oled    True    0x80    display: not bright at start
    Set Ok    6    1    1
    Wait For Oled    True    0x10    display: dim not applied
    Set Ok    6    1    2
    Wait For Oled    False    0    display: brightness off left the panel on
    Set Ok    6    1    0
    Wait For Oled    True    0x80    display: bright not restored
    Set Ok    2    2    false
    Wait For Oled    False    0    display: panel stayed on with the purifier off
    Set Ok    2    2    true
    Wait For Oled    True    0x80    display: panel not back on with power

A Touch Leaves The Panel Dark While Powered Off
    [Tags]    display-brightness
    Establish Link
    # The boot screen holds the panel for its first 2 s.
    Host Run    2000
    Wait For Oled    True    0x80    display: not bright at start
    Set Ok    2    2    false
    Wait For Oled    False    0    display: panel stayed on with the purifier off
    # Before, a touch woke the main screen for 10 s although the purifier was off.
    Execute Command    sysbus.i2c3.touch Touched true
    Run Ms    200
    Execute Command    sysbus.i2c3.touch Touched false
    FOR    ${i}    IN RANGE    25
        Run Ms    20
        ${on}=    Oled    On
        Should Be Equal    ${on}    False    msg=display: a touch lit the panel with the purifier off
    END

Pairing Code Is Drawn And Hidden
    [Tags]    display-qr
    Establish Link
    # The boot screen holds the panel for its first 2 s.
    Host Run    2000
    Wait For Oled    True    0x80    display: not bright at start
    Set Ok    6    1    2
    Wait For Oled    False    0    display: brightness 0 left the panel on
    # The code is shown bright whatever the brightness setting, with the full 5:00 left.
    Set Ok    91    20    "300,34970112332,MT:Y.K9042C00KA0648G00"
    Wait For Oled    True    0x80    display: pairing code not shown bright
    ${qr}=    Snapshot    qr
    Frame Should Match Golden    ${qr}    qr_pairing
    Set Ok    91    20    ""
    Wait For Oled    False    0    display: panel stayed on after the code was hidden

A Window Without A Code Marks The Main Screen
    [Tags]    display-qr
    Establish Link
    # The boot screen holds the panel for its first 2 s.
    Host Run    2000
    Wait For Oled    True    0x80    display: not bright at start
    ${caps}=    Host Get    91    2
    Should Be True    int($caps) & 32    msg=display: capability bit 32 (window indicator) missing
    # Bottom centre before: only the descender of the PM2.5 label.
    ${before}=    Snapshot    plain
    Frame Region Should Match Golden    ${before}    main_pm12    42    80    86    95
    # The Matter mark and 5:00 between temperature and humidity; the rest stays the main screen.
    Set Ok    91    20    "300"
    Host Run    300
    ${marked}=    Snapshot    window
    Frame Region Should Match Golden    ${marked}    main_window_300    42    80    86    95
    ${on}=    Oled    On
    Should Be Equal    ${on}    True    msg=display: panel went off with the mark
    Set Ok    91    20    ""
    Host Run    300
    ${after}=    Snapshot    hidden
    Frame Region Should Match Golden    ${after}    main_pm12    42    80    86    95

Identify Beeps Once And Blinks The Dark Panel
    [Tags]    display-identify
    Establish Link
    # The boot screen holds the panel for its first 2 s.
    Host Run    2000
    ${caps}=    Host Get    91    2
    Should Be True    int($caps) & 64    msg=display: capability bit 64 (identify) missing
    # Buzzer and panel off by setting: identify is heard and seen anyway.
    Set Ok    5    1    false
    Set Ok    6    1    2
    Wait For Oled    False    0    display: brightness off left the panel on
    Set Ok    91    21    3
    ${beep}=    Evaluate    []
    ${panel}=    Evaluate    []
    FOR    ${i}    IN RANGE    60
        Host Run    20
        ${sounding}=    Buzzer Sounding
        ${on}=    Oled    On
        Evaluate    $beep.append($sounding)
        Evaluate    $panel.append($on == 'True')
    END
    ${beeped}=    Evaluate    sum($beep)
    Should Be True    2 <= $beeped <= 12    msg=display: identify chirp missing or too long (${beeped} samples)
    ${changes}=    Evaluate    sum(1 for a, b in zip($panel, $panel[1:]) if a != b)
    Should Be True    $changes >= 2    msg=display: panel did not blink (${panel})
    Should Contain    ${panel}    ${True}    msg=display: identify left the panel dark
    # After its 3 s the panel is dark again and stays dark.
    Host Run    2000
    Wait For Oled    False    0    display: identify did not end
    # 0 stops at once.
    Set Ok    91    21    60
    Host Run    300
    Set Ok    91    21    0
    Wait For Oled    False    0    display: identify 0 did not stop
    Host Run    1200
    ${on}=    Oled    On
    Should Be Equal    ${on}    False    msg=display: panel lit after identify 0
    ${code}=    Host Set    91    21    601
    Should Be Equal As Integers    ${code}    -4005    msg=display: 601 s accepted

A Malformed Pairing Code Is Refused
    [Tags]    display-qr
    Establish Link
    # The boot screen holds the panel for its first 2 s.
    Host Run    2000
    Set Ok    6    1    2
    Wait For Oled    False    0    display: brightness off left the panel on
    FOR    ${bad}    IN    "300,34970112332"    "x,34970112332,MT:Y.K9042C00KA0648G00"    "300,1234,MT:Y.K9042C00KA0648G00"
        ${code}=    Host Set    91    20    ${bad}
        Should Be Equal As Integers    ${code}    -4005    msg=display: ${bad} not refused as out of range
    END
    Host Run    300
    ${on}=    Oled    On
    Should Be Equal    ${on}    False    msg=display: a refused code lit the panel
