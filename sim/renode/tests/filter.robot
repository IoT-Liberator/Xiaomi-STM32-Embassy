*** Settings ***
Resource          common.resource
Test Tags         filter
Test Setup        Prepare Link Machine
Test Teardown     Run Keywords    Link Teardown    AND    Model Shadow Should Match Timer    AND    Test Teardown

*** Keywords ***
Seed Word
    [Arguments]    ${offset}    ${value}
    FOR    ${i}    IN RANGE    4
        ${address}=    Evaluate    $offset + $i
        ${byte}=    Evaluate    ($value >> (8 * $i)) & 255
        Execute Command    sysbus.i2c1.nv Poke ${address} ${byte}
    END

Seed Filter
    [Arguments]    ${use}    ${max}
    Seed Word    ${0x0244}    ${use}
    Seed Word    ${0x0298}    ${max}

Collect Filter
    [Documentation]    Runs ${duration} ms, reads 4:5 and 4:3 at the end, and returns every value of each
    ...    since ${since} (reports and reads).
    [Arguments]    ${since}    ${duration}
    Host Run    ${duration}
    Host Get    4    5
    Host Get    4    3
    ${hours}=    Host History    4    5    ${since}
    ${pct}=    Host History    4    3    ${since}
    ${hours}=    Evaluate    [int(v) for v in $hours]
    ${pct}=    Evaluate    [int(v) for v in $pct]
    RETURN    ${hours}    ${pct}

Only Filter
    [Arguments]    ${since}    ${duration}    ${hours}    ${pct}    ${failure}
    ${h}    ${p}=    Collect Filter    ${since}    ${duration}
    Should Not Be Empty    ${h}    msg=${failure} (no 4:5)
    Should Be True    set($h) == {${hours}} and set($p) == {${pct}}    msg=${failure} (4:5 ${h}, 4:3 ${p})

Set Manual Level
    [Arguments]    ${level}
    ${code}=    Host Set    2    5    3
    Should Be Equal As Integers    ${code}    0    msg=filter: manual mode refused
    ${code}=    Host Set    2    4    ${level}
    Should Be Equal As Integers    ${code}    0    msg=filter: level refused

Wear Window
    [Documentation]    Wear follows the PM2.5 class of the air, not the fan level: header 0x43
    ...    frames are reported raw, so ${pm} is the value the firmware classifies.
    [Arguments]    ${use}    ${pm}    ${level}    ${early}    ${later}
    Seed Filter    ${use}    ${3500}
    Execute Command    sysbus.pms Header 0x43
    Execute Command    sysbus.pms Pm25 ${pm}
    Establish Link
    Set Manual Level    ${level}
    ${h}    ${p}=    Collect Filter    0    ${early}
    Should Contain    ${h}    ${100}    msg=wear: initial hour missing
    Should Contain    ${p}    ${97}    msg=wear: initial life missing
    Should Not Contain    ${h}    ${101}    msg=wear: advanced too early
    ${since}=    Host Now
    ${h}    ${p}=    Collect Filter    ${since}    ${later}
    Should Contain    ${h}    ${101}    msg=wear: next hour missing

*** Test Cases ***
Stored Filter Values Are Reported
    [Tags]    filter-seed
    Seed Filter    ${360000}    ${3500}
    Establish Link
    Only Filter    0    3000    100    97    seed: stored values missing

Heavy Air Wears At Twice The Rate
    [Tags]    filter-flat
    # PM2.5 200 is above 150. The first second, before a reading, counts light: shorter than
    # the early-window margin. The lowest level shows the fan speed does not decide the class.
    Wear Window    ${363580}    ${200}    ${1}    7000    7000

Medium Air Wears At One And A Half Times The Rate
    [Tags]    filter-flat
    # PM2.5 100: above the default "good" threshold 75, at most 150.
    Wear Window    ${363570}    ${100}    ${2}    16000    8000

Clean Air Wears At The Base Rate
    # PM2.5 20 at the highest level: still light.
    Wear Window    ${363590}    ${20}    ${3}    7000    7000

A Stopped Fan Does Not Wear The Filter
    [Tags]    filter-stopped
    Seed Filter    ${363590}    ${3500}
    Establish Link
    ${code}=    Host Set    2    2    false
    Should Be Equal As Integers    ${code}    0    msg=stopped: power off refused
    ${h}    ${p}=    Collect Filter    0    20000
    Should Contain    ${h}    ${100}    msg=stopped: initial hour missing
    Should Not Contain    ${h}    ${101}    msg=stopped: advanced while off
    Execute Command    sysbus.gpioPortB.door Press
    ${code}=    Host Set    2    2    true
    Should Be Equal As Integers    ${code}    0    msg=stopped: power on refused
    ${since}=    Host Now
    ${h}    ${p}=    Collect Filter    ${since}    20000
    Should Not Contain    ${h}    ${101}    msg=stopped: advanced with door open
    # Two-sided: with the door closed again the same demand does wear the filter.
    Execute Command    sysbus.gpioPortB.door Release
    ${since}=    Host Now
    ${h}    ${p}=    Collect Filter    ${since}    16000
    Should Contain    ${h}    ${101}    msg=stopped: no wear after the door closed

An Unrecognised EEPROM Gives No Filter Values
    Execute Command    sysbus.i2c1.nv Blank
    Establish Link
    Host Run    5000
    ${hours}=    Host Get    4    5
    ${life}=    Host Get    4    3
    Should Be Equal As Integers    ${hours}    -4004    msg=unknown: 4:5 has a value
    Should Be Equal As Integers    ${life}    -4004    msg=unknown: 4:3 has a value

An Out Of Range Filter Life Falls Back To The Default
    [Tags]    filter-seed
    Seed Filter    ${1260000}    ${0}
    Establish Link
    Only Filter    0    3000    350    90    seed: default life missing

An Exhausted Filter Reports Zero
    [Tags]    filter-seed
    Seed Filter    ${7203600}    ${2000}
    Establish Link
    Only Filter    0    3000    2001    0    seed: exhausted life missing
