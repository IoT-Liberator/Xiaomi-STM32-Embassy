*** Settings ***
Documentation     The curves over service 91 (MIIO_EXTENSIONS.md, 91:30-91:33), on the sim-curve-forced build:
...               a synthetic EEPROM and a qualified board. Run with ELF set to that build.
Resource          common.resource
Test Tags         curve
Test Setup        Prepare Link Machine
Test Teardown     Run Keywords    Link Teardown    AND    Model Shadow Should Match Timer    AND    Test Teardown

*** Test Cases ***
The Curve Is Offered And Readable
    Establish Link
    Host Run    1000
    ${caps}=    Host Get    91    2
    Should Be True    int($caps) & 2    msg=curve: capability bit 2 missing
    ${curve}=    Host Get    91    30
    ${fields}=    Evaluate    $curve.strip('"').split(',')
    Length Should Be    ${fields}    16    msg=curve: 91:30 is not 16 fields

A Curve Write Is Applied And Reported
    Establish Link
    Host Run    1000
    ${since}=    Host Now
    ${code}=    Host Set    91    31    "0,3,120,5,4"
    Should Be Equal As Integers    ${code}    0    msg=curve: SetCurve refused
    Host Run    1000
    ${reports}=    Host History    91    30    ${since}
    ${match}=    Evaluate    [r for r in $reports if ',3,120,5,4,' in r]
    Should Not Be Empty    ${match}    msg=curve: 91:30 not reported with the new parameters
