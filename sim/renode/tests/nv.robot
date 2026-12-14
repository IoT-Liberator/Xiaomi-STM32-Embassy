*** Settings ***
Resource          common.resource
Test Tags         nv
Test Setup        Prepare Link Machine
Test Teardown     Run Keywords    Link Teardown    AND    Model Shadow Should Match Timer    AND    Test Teardown

*** Keywords ***
Nv Value
    [Arguments]    ${property}
    ${text}=    Execute Command    sysbus.i2c1.nv ${property}
    ${value}=    Evaluate    int($text.strip(), 0)
    RETURN    ${value}

Decode Nv Log
    Execute File Command    sysbus.usart2 CloseFileBackend    ${FAULT_LOG}
    ${result}=    Run Process    sh    -c    "$1" -e "$2" < "$3"    sh    %{DEFMT_PRINT=defmt-print}    ${ELF}    ${FAULT_LOG}
    Should Be Equal As Integers    ${result.rc}    0    msg=nv: defmt decoding failed
    RETURN    ${result.stdout}

Nv Log Should Contain
    [Arguments]    ${log}    ${text}    ${failure}
    Should Contain    ${log}    ${text}    msg=${failure}

Nv Fault Seen
    [Documentation]    Whether bit 5 (32) of the service 91 fault mask was ever reported or read.
    ${masks}=    Host History    91    3
    ${now}=    Host Get    91    3
    ${seen}=    Evaluate    any(int(m) & 32 for m in $masks)
    RETURN    ${seen}

Nv Fault Should Be Present
    ${seen}=    Nv Fault Seen
    Should Be True    ${seen}    msg=nvm: 91:3 bit 5 missing

Nv Fault Should Be Absent
    [Arguments]    ${failure}
    ${seen}=    Nv Fault Seen
    Should Not Be True    ${seen}    msg=${failure}

Nv Should Not Be Written
    ${writes}=    Nv Value    DataWrites
    Should Be Equal As Integers    ${writes}    0    msg=write: the EEPROM was written

*** Test Cases ***
The Whole EEPROM Is Read Twice And Never Written
    [Tags]    nv-write
    Execute Command    sysbus.i2c1.nv Poke 0x0000 1
    Execute Command    sysbus.i2c1.nv Poke 0x0040 2
    Execute Command    sysbus.i2c1.nv Poke 0x0203 3
    Execute Command    sysbus.i2c1.nv Poke 0x1000 4
    Execute Command    sysbus.i2c1.nv Poke 0x1FFF 5
    ${value}=    Nv Value    Digest
    ${digest}=    Evaluate    '%08x' % ${value}
    Start Fault Log
    Establish Link
    Host Run    3000
    ${reads}=    Nv Value    Reads
    Should Be True    $reads >= 1024    msg=nv: fewer read transfers than two passes
    ${log}=    Decode Nv Log
    Nv Log Should Contain    ${log}    nv: recognised digest=${digest}    nv: digest of the loaded image differs
    Nv Fault Should Be Absent    nvm: fault reported for a good EEPROM
    Nv Should Not Be Written

A Blank EEPROM Is Reported As A Storage Fault
    [Tags]    nv-marker    nv-write
    Execute Command    sysbus.i2c1.nv Blank
    ${value}=    Nv Value    Digest
    ${digest}=    Evaluate    '%08x' % ${value}
    Start Fault Log
    Establish Link
    Host Run    5000
    Nv Fault Should Be Present
    ${log}=    Decode Nv Log
    Nv Log Should Contain    ${log}    nv: unrecognised digest=${digest}    nv: blank image not logged as unrecognised
    Nv Should Not Be Written

A Read Glitch Is Caught By The Second Pass
    [Tags]    nv-verify    nv-write
    Execute Command    sysbus.i2c1.nv GlitchOnRead 100
    ${value}=    Nv Value    Digest
    ${digest}=    Evaluate    '%08x' % ${value}
    Start Fault Log
    Establish Link
    Host Run    3000
    ${log}=    Decode Nv Log
    Nv Log Should Contain    ${log}    nv: recognised digest=${digest}    verify: digest of the loaded image differs
    ${reads}=    Nv Value    Reads
    Should Be True    $reads >= 1124    msg=verify: too few read transfers after glitch
    Nv Fault Should Be Absent    verify: fault reported after a recovered glitch
    Nv Should Not Be Written

An EEPROM That Never Reads The Same Twice Is A Storage Fault And The Bus Stays In Use
    [Documentation]    The pauses between read-outs release the bus: the first T/RH reading is still before 1.3 s.
    [Tags]    nv-write    nv-fault    nv-bus
    Execute Command    sysbus.i2c1.nv Noisy true
    Start Fault Log
    Establish Link
    Host Run    8000
    Nv Fault Should Be Present
    Host Run    5000
    ${temp}=    Host Get    3    8
    ${rh}=    Host Get    3    7
    Should Be True    str($temp) == '21.5' and str($rh) == '40'    msg=bus: T/RH readings did not start after the read-out
    ${log}=    Decode Nv Log
    Nv Log Should Contain    ${log}    nv: unreadable    nv: unstable device not logged as unreadable
    ${on_time}=    Evaluate    any(float(line.split()[0]) < 1.3 for line in $log.splitlines() if "th: first reading" in line)
    Should Be True    ${on_time}    msg=bus: T/RH polling waited for the read-out
    Nv Should Not Be Written

A Stored Off Never Runs The Motor, Even With A Slow Read-Out
    [Documentation]    The start-up settings are a placeholder (power on) until the EEPROM is read. With Off stored
    ...    (RUN_STATE 0) and a read-out that needs a second attempt, the fan must not run at any time.
    [Tags]    nv-restore    nv-demand
    Execute Command    sysbus.i2c1.nv Poke 0x01E0 0
    Execute Command    sysbus.i2c1.nv Poke 0x01E1 0
    Execute Command    sysbus.i2c1.nv Poke 0x01E2 0
    Execute Command    sysbus.i2c1.nv Poke 0x01E3 0
    Execute Command    sysbus.i2c1.nv GlitchOnRead 100
    Start Fault Log
    FOR    ${step}    IN RANGE    300
        Run Ms    10
        ${clock}=    Fan Value    ClockHz
        Should Be Equal As Integers    ${clock}    0    msg=nv: the motor ran before or despite the stored Off
    END
    ${episodes}=    Fan Value    RunEpisodes
    Should Be Equal As Integers    ${episodes}    0    msg=nv: the motor ran before or despite the stored Off
    ${log}=    Decode Nv Log
    Nv Log Should Contain    ${log}    nv: load attempt 1 failed    nv: the read-out was not delayed by a retry
    Nv Log Should Contain    ${log}    power=false    nv: the stored Off was not restored

A Failed Read-Out Runs The Motor Only After It Has Ended
    [Documentation]    An EEPROM that never reads the same twice ends as unreadable; the start-up settings then stay
    ...    (power on). The motor may start only after the read-out: no EEPROM read happens after its first run.
    [Tags]    nv-restore    nv-failed-demand
    Execute Command    sysbus.i2c1.nv Noisy true
    ${started}=    Set Variable    ${False}
    FOR    ${step}    IN RANGE    800
        Run Ms    10
        ${clock}=    Fan Value    ClockHz
        IF    ${clock} > 0
            ${started}=    Set Variable    ${True}
            BREAK
        END
    END
    Should Be True    ${started}    msg=nv: the motor did not start after the failed read-out
    ${reads}=    Nv Value    Reads
    Run Ms    1000
    ${later}=    Nv Value    Reads
    Should Be Equal As Integers    ${later}    ${reads}    msg=nv: the motor ran while the EEPROM was still being read
