*** Settings ***
Resource          common.resource
Test Tags         bootattempt
Test Setup        Prepare Link Machine
Test Teardown     Run Keywords    Link Teardown    AND    Test Teardown

*** Variables ***
# RECORD_ADDR, MAGIC and LIMIT from mcu/boards/board-3h/src/boot_attempt.rs.
${RECORD}         0x2003FFF0
${ZERO}           0xB07A00FF
${ONE}            0xB07A01FE
${TWO}            0xB07A02FD
${THREE}          0xB07A03FC
${LIMIT}          3

*** Keywords ***
Preset Record
    [Arguments]    ${word}
    Execute Command    sysbus WriteDoubleWord ${RECORD} ${word}

Preset Encoded Record
    [Arguments]    ${word}
    Preset Record    ${word}

Record Should Be
    [Arguments]    ${word}
    ${first}=    Execute Command    sysbus ReadDoubleWord ${RECORD}
    ${expected}=    Evaluate    int($word, 0) if isinstance($word, str) else int($word)
    ${actual}=    Evaluate    int($first.strip(), 0)
    Should Be Equal As Integers    ${actual}    ${expected}    msg=bootattempt: wrong record word

Wait For Healthy Record
    FOR    ${elapsed}    IN RANGE    0    5000    50
        ${first}=    Execute Command    sysbus ReadDoubleWord ${RECORD}
        ${healthy}=    Evaluate    int($first.strip(), 0) == int($ZERO, 0)
        IF    $healthy    RETURN
        Host Run    50
    END
    Fail    bootattempt: healthy mark missing

Loader PC Should Be Stopped
    ${pc}=    Execute Command    cpu PC
    ${value}=    Evaluate    int($pc.strip(), 0)
    Should Be Equal As Integers    ${value}    0x0800010C    msg=bootattempt: loader did not regain control

Host Comes Up
    [Documentation]    The ESP32 starts answering from now on.
    Host Skip
    Host Wait Line    get_down    4000

*** Test Cases ***
A Fresh Start Counts One Attempt And Marks It Healthy
    Run Ms    500
    Record Should Be    ${ONE}
    Run Ms    2000
    Record Should Be    ${ONE}
    # Supervisor progress alone is not enough: the host has not answered yet.
    Run Ms    2000
    Record Should Be    ${ONE}
    Host Comes Up
    Wait For Healthy Record
    Wait For Clock    ${DEMAND_HZ}    3000    bootattempt: fan did not start

An Earlier Unhealthy Attempt Is Counted
    Preset Encoded Record    ${TWO}
    Run Ms    500
    Record Should Be    ${THREE}
    Host Comes Up
    Wait For Healthy Record

Without An Answer From The Host The Boot Stays Counted And Resets
    [Documentation]    healthy.rs HOST_ANSWER_BOUND (60 s): no MIIO exchange, so the
    ...    attempt is never cleared and the MCU stops the fan and resets.
    Run Ms    59000
    Record Should Be    ${ONE}
    Run Ms    1500
    Record Should Be    ${ONE}
    Reset Should Have Been Requested    bootattempt: no reset without an answer from the host

A Damaged Record Is A Fresh Start
    Preset Record    0xB07A0300
    Run Ms    500
    Record Should Be    ${ONE}
    Wait For Clock    ${DEMAND_HZ}    3000    bootattempt: fan did not start

After Three Unhealthy Attempts Control Returns To The Loader
    Preset Encoded Record    ${THREE}
    Preset Stock Hand-Off State
    Install Loader Epilogue
    Execute Command    sysbus WriteWord 0x08000120 0x4770
    Execute Command    sysbus WriteDoubleWord 0x0800003C 0x08000121
    Run Ms    200
    Loader PC Should Be Stopped
    ${vtor}=    Execute Command    sysbus ReadDoubleWord 0xE000ED08
    ${vtor_value}=    Evaluate    int($vtor.strip(), 0)
    Should Be Equal As Integers    ${vtor_value}    0x08000000
    ${ctrl}=    Execute Command    sysbus ReadDoubleWord 0xE000E010
    ${ctrl_bits}=    Evaluate    int($ctrl.strip(), 0) & 7
    Should Be Equal As Integers    ${ctrl_bits}    7
    ${primask}=    Execute Command    cpu GetRegister "PRIMASK"
    ${mask}=    Evaluate    int($primask.strip(), 0)
    Should Be Equal As Integers    ${mask}    0
    ${sp}=    Execute Command    cpu SP
    ${stack}=    Evaluate    int($sp.strip(), 0)
    Should Be Equal As Integers    ${stack}    0x20001000
    Record Should Be    ${ZERO}
    Clock Should Be    0
    ${usart}=    Execute Command    sysbus ReadDoubleWord 0x4001100C
    ${enabled}=    Evaluate    int($usart.strip(), 0) & 0x2000
    Should Be Equal As Integers    ${enabled}    0x2000
    Run Ms    3500
    Record Should Be    ${ZERO}
    Loader PC Should Be Stopped
