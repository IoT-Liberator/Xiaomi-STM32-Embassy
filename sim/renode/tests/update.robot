*** Settings ***
Resource          common.resource
Test Tags         update
Test Setup        Prepare Link Machine
Test Teardown     Run Keywords    Link Teardown    AND    Model Shadow Should Match Timer    AND    Test Teardown

*** Variables ***
# Flash addresses: mcu/boards/board-3h/src/update_entry.rs.
${FLAG}           0x08008000
${SECTOR2_END}    0x0800BFFF
${SECTORS01_START}    0x08000000
${SECTORS01_END}    0x08007FFF

*** Keywords ***
Read Flash Byte
    [Arguments]    ${address}
    ${text}=    Execute Command    sysbus ReadByte ${address}
    ${value}=    Evaluate    int($text.strip(), 0)
    RETURN    ${value}

Read Slot Samples
    ${values}=    Evaluate    []
    FOR    ${base}    IN    0x0800C000    0x0800C200
        FOR    ${offset}    IN RANGE    16
            ${address}=    Evaluate    hex(int($base, 0) + $offset)
            ${value}=    Read Flash Byte    ${address}
            Evaluate    $values.append($value)
        END
    END
    RETURN    ${values}

*** Test Cases ***
The Running Image Is Described On Service 91
    [Documentation]    91:5 is the version "maj.min.patch+build8hex"; 91:4 ("len,crc8hex") has a value only
    ...    for an image the stock bootloader can describe (none in the simulation).
    Establish Link
    ${version}=    Host Get    91    5
    Should Match Regexp    ${version}    ^"\\d+\\.\\d+\\.\\d+\\+[0-9a-f]{8}"$    msg=update: 91:5 is ${version}
    ${image}=    Host Get    91    4
    Should Be True    str($image) == '-4004' or __import__('re').fullmatch(r'"\\d+,[0-9a-f]{8}"', str($image))    msg=update: 91:4 is ${image}

Miio Update Fw Stops The Fan Writes Only The Flag And Resets
    [Documentation]    The stock path, the only one: the ESP32 answers a poll with `down update_fw`. The
    ...    application says nothing more (the stock bootloader answers the sender), stops the fan, waits at
    ...    most MIIO_UPDATE_STOP_MAX_MS for a standstill and does the stock flag protocol.
    # The reset clears the timers, so the model-shadow comparison of the common teardown does not apply.
    [Teardown]    Run Keywords    Link Teardown    AND    Test Teardown
    FOR    ${address}    IN    0x08000000    0x08003FFC    0x08004000    0x08007FFF
        Execute Command    sysbus WriteByte ${address} 0x5A
    END
    Execute Command    sysbus WriteByte ${FLAG} 0x00
    Execute Command    sysbus WriteByte 0x08008001 0x5A
    Execute Command    sysbus WriteByte ${SECTOR2_END} 0x5A
    ${before}=    Read Slot Samples
    Establish Link
    ${code}=    Host Set    2    5    3
    ${code}=    Host Set    2    4    3
    Wait For Link Clock    1600    1500    update: fan did not reach 1600
    # A counted attempt (record word for one, boot_attempt.rs): only a verified flag clears it.
    Execute Command    sysbus WriteDoubleWord 0x2003FFF0 0xB07A01FE
    Host Answer Polls With    update
    ${asked}=    Host Now
    Host Wait Line    get_down    1000    ${asked}
    ${stopped}=    Set Variable    ${None}
    FOR    ${elapsed}    IN RANGE    10    300    10
        Host Run    10    10
        ${clock}=    Fan Value    ClockHz
        IF    $clock == 0
            ${stopped}=    Set Variable    ${elapsed}
            BREAK
        END
    END
    Should Not Be Equal    ${stopped}    ${None}    msg=update: fan not stopped after update_fw
    # The hand-over waits for the standstill (500 ms quiet), at most MIIO_UPDATE_STOP_MAX_MS.
    ${flagged}=    Set Variable    ${None}
    FOR    ${elapsed}    IN RANGE    10    1500    10
        Host Run    10    10
        ${flag_byte}=    Read Flash Byte    ${FLAG}
        IF    $flag_byte == 1
            ${flagged}=    Set Variable    ${elapsed}
            BREAK
        END
    END
    Should Not Be Equal    ${flagged}    ${None}    msg=update: flag byte not programmed
    Should Be True    ${flagged} >= 400    msg=update: hand-over before standstill (${flagged} ms after the stop)
    ${answered}=    Host Now
    Host Run    1000
    ${lines}=    Host Lines    ${EMPTY}    ${answered}
    ${all}=    Host Lines    ${EMPTY}    ${asked}
    Should Be Empty    ${lines}    msg=update: the application spoke after update_fw: ${lines} (${answered} ms; all since the request: ${all})
    ${flag_byte}=    Read Flash Byte    ${FLAG}
    Should Be Equal As Integers    ${flag_byte}    1    msg=update: flag byte not programmed
    FOR    ${address}    IN    0x08008001    ${SECTOR2_END}
        ${value}=    Read Flash Byte    ${address}
        Should Be Equal As Integers    ${value}    0xFF    msg=update: flag sector not erased
    END
    FOR    ${address}    IN    0x08000000    0x08003FFC    0x08004000    0x08007FFF
        ${value}=    Read Flash Byte    ${address}
        Should Be Equal As Integers    ${value}    0x5A    msg=update: flash outside the flag sector changed
    END
    ${after}=    Read Slot Samples
    Should Be Equal    ${before}    ${after}    msg=update: flash outside the flag sector changed
    Reset Should Have Been Requested    update: no system reset after update_fw
    ${record}=    Execute Command    sysbus ReadDoubleWord 0x2003FFF0
    Should Be Equal As Integers    ${record}    0xB07A00FF    msg=update: attempts not cleared after a verified flag

The Same Path Works For A Host That Never Probed Service 91
    [Teardown]    Run Keywords    Link Teardown    AND    Test Teardown
    Execute Command    sysbus WriteByte ${FLAG} 0x00
    Host Wait Line    get_down    4000    0
    Wait For Link Clock    1000    3000    update: auto fan did not start
    Host Answer Polls With    update
    Host Run    1500
    ${clock}=    Fan Value    ClockHz
    Should Be Equal As Integers    ${clock}    0    msg=update: fan running after update_fw
    ${flag_byte}=    Read Flash Byte    ${FLAG}
    Should Be Equal As Integers    ${flag_byte}    1    msg=update: flag byte not programmed
    Reset Should Have Been Requested    update: no system reset after update_fw
