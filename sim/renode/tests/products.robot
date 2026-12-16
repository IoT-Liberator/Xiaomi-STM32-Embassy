*** Settings ***
Resource          common.resource
Test Setup        Start Product
Test Teardown     Run Keywords    Link Teardown    AND    Test Teardown

*** Variables ***
${FW_VERSION}    ${EMPTY}

*** Keywords ***
Start Product
    [Arguments]    ${packed}=${False}
    FOR    ${source}    IN    ProductDevices    CompareZeroFix    Sht3xModel    Ee24Model
        Execute File Command    include    ${CURDIR}/../models/${source}.cs
    END
    IF    $PRODUCT == "za1"
        Execute File Command    include    ${CURDIR}/../models/ProductDma.cs
    END
    Execute Command    mach create
    Execute File Command    machine LoadPlatformDescription    ${CURDIR}/../platforms/${PRODUCT}.repl
    ${base}=    Evaluate    "0x08002000" if $PRODUCT == "za1" else "0x08008000"
    IF    ${packed}
        Execute File Command    sysbus LoadBinary    ${PAYLOAD}    ${base}
    ELSE
        Execute File Command    sysbus LoadELF    ${ELF}
    END
    Execute Command    cpu VectorTableOffset ${base}
    ${motor}=    Evaluate    {"meb1":0x40000400,"mb5":0x40000000,"vb4":0x40000800,"za1":0x40000000}[$PRODUCT]
    Set Test Variable    ${TIMER}    ${motor}
    ${bus}=    Evaluate    "i2c2" if $PRODUCT == "vb4" else "i2c1"
    Set Test Variable    ${NV}    sysbus.${bus}.nv
    Execute Command    ${NV} Blank
    IF    $PRODUCT in ("mb5", "vb4")
        ${marker}=    Evaluate    b"smartmi_air_va2" + bytes(1)
        FOR    ${index}    IN RANGE    16
            Execute Command    ${NV} Poke ${32 + ${index}} ${marker}[${index}]
        END
    END
    ${link}=    Evaluate    {"vb4":"uart4","za1":"usart2"}.get($PRODUCT, "usart1")
    ${id}=    Evaluate    uuid.uuid4().hex    modules=uuid
    Host Start    ${TEMPDIR}/miio-${id}.bin    ${link}

Property Equals
    [Arguments]    ${siid}    ${piid}    ${expected}
    ${value}=    Host Get    ${siid}    ${piid}
    Should Be Equal As Strings    ${value}    ${expected}

Register Equals
    [Arguments]    ${address}    ${expected}    ${mask}=0xffffffff
    ${value}=    Execute Command    sysbus ReadDoubleWord ${address}
    ${number}=    Evaluate    int($value.strip(),0) & int(str($mask),0)
    Should Be Equal As Integers    ${number}    ${expected}    msg=Register ${address} returned ${value}, expected ${expected} with mask ${mask}

Saved Byte Equals
    [Arguments]    ${address}    ${expected}
    ${value}=    Execute Command    ${NV} Peek ${address}
    Should Be Equal As Integers    ${value}    ${expected}

*** Test Cases ***
Board Boots And Exchanges MIIO
    Host Wait Line    get_down    4000    0
    ${text}=    Host Text
    Should Contain    ${text}    .${PRODUCT}
    Should Not Contain    ${text}    ${SPACE}91${SPACE}
    Establish Link
    Host Run    300
    ${bytes}=    Execute Command    sysbus.spi2.oled DataBytes
    Should Be True    int($bytes.strip(),0) >= 6144
    IF    $PRODUCT == "za1"
        Register Equals    0x40005804    60    63
        Register Equals    0x4000581c    300
        Register Equals    0x40005820    60
        ${prefix}=    Execute Command    sysbus.spi2.oled Prefix
        Should Contain    ${prefix}    FD12AE200021104F22005F
        ${frames}=    Execute Command    sysbus.dma1 FullFrames
        Should Be True    int($frames.strip(),0) >= 1
        ${errors}=    Execute Command    sysbus.dma1 Errors
        Should Be Equal As Integers    ${errors}    0
        Host Ask    down set_properties 2 1 true 2 5 1
        Property Equals    2    5    1
    ELSE
        Host Ask    down set_properties 2 1 true 2 4 1 2 5 3
        Property Equals    2    4    1
        Property Equals    2    5    3
    END
    Host Run    550
    ${psc}    ${arr}    ${ccr}    ${pin}=    Evaluate    {"meb1":(71,8509,4255,"A"),"mb5":(71,8927,4463,"B"),"vb4":(576,1023,511,"C"),"za1":(960,1189,594,"B")}[$PRODUCT]
    ${compare}=    Evaluate    0x3c if $PRODUCT == "vb4" else 0x38
    Register Equals    ${TIMER + 40}    ${psc}
    Register Equals    ${TIMER + 44}    ${arr}
    Register Equals    ${TIMER + ${compare}}    ${ccr}
    Register Equals    ${TIMER}    1    1
    ${saved}=    Evaluate    {"meb1":0,"mb5":0x4c,"vb4":0x4c,"za1":0x1e0}[$PRODUCT]
    Saved Byte Equals    ${saved}    1
    ${writes}=    Execute Command    ${NV} DataWrites
    ${expected}=    Evaluate    {"meb1":3,"mb5":5,"vb4":5,"za1":2}[$PRODUCT]
    Should Be Equal As Integers    ${writes}    ${expected}
    Execute Command    sysbus.gpioPort${pin}.guard Press
    Host Run    20
    Register Equals    ${TIMER}    0    1
    IF    $PRODUCT in ("mb5","vb4")
        Host Wait Event    9    3    2000    0
        Property Equals    9    6    true
    END
    Execute Command    sysbus.gpioPort${pin}.guard Release
    IF    $PRODUCT in ("mb5","vb4")
        Host Run    600
        Register Equals    ${TIMER}    1    1
        ${lid}=    Evaluate    "D" if $PRODUCT == "mb5" else "A"
        Execute Command    sysbus.gpioPort${lid}.lid Press
        Host Run    20
        Register Equals    ${TIMER}    0    1
        Host Wait Event    9    4    2000    0
        Property Equals    9    6    false
        ${doors}=    Host Events    9    3
        Length Should Be    ${doors}    1
        Execute Command    sysbus.gpioPort${lid}.lid Release
    END

Two UARTs Climate And Product Controls
    Establish Link
    Host Set    2    1    true
    Send Particle Sample    ${PRODUCT}
    IF    $PRODUCT == "vb4"
        Host Run    30
        Send Particle Sample    ${PRODUCT}    0    39
    END
    Host Run    60
    IF    $PRODUCT == "za1"
        Property Equals    3    6    20
        Property Equals    3    8    21.5
        ${tvoc}=    Host Get    3    1
        Should Be True    str($tvoc) in ("45","49","55")
        Host Set    15    13    true
        FOR    ${byte}    IN    0x1a    0    3    0    0x66
            Execute Command    sysbus.usart1 WriteChar ${byte}
        END
        Host Run    100
        Property Equals    2    5    1
        Saved Byte Equals    0x45    1
        Host Run    6000    100
        ${count}=    Execute Command    sysbus.i2c2.gas Compensations
        Should Be True    int($count.strip(),0) > 0
    ELSE
        Property Equals    3    4    20
        Property Equals    3    7    22.0
    END
    IF    $PRODUCT == "meb1"
        Property Equals    3    8    8
        Property Equals    3    9    0
        Send Particle Sample    ${PRODUCT}    1
        Host Run    40
        Property Equals    3    4    20
        Property Equals    3    8    39
        Property Equals    3    9    4
        Execute Command    sysbus.i2c3.touch Keys 4
        Execute Command    sysbus.gpioPortA.keys Press
        Host Run    100
        Execute Command    sysbus.i2c3.touch Keys 0
        Execute Command    sysbus.gpioPortA.keys Release
        Host Run    60
        Property Equals    2    6    true
        Saved Byte Equals    0x81    1
    ELSE IF    $PRODUCT in ("mb5","vb4")
        IF    $PRODUCT == "vb4"
            Property Equals    3    8    39
            Property Equals    3    9    4
            Host Set    15    1    6
        ELSE
            Host Set    9    5    6
        END
        Property Equals    9    5    6
        ${low}=    Evaluate    0 if $PRODUCT == "vb4" else 170
        Saved Byte Equals    0x74    ${low}
        Saved Byte Equals    0x75    5
        Host Set    9    5    11
        Host Set    2    4    2
        Host Run    700
        Property Equals    9    4    600
        IF    $PRODUCT == "vb4"
            Property Equals    15    1    11
        END
    END

Verified Transfer Boots With Saved Power And Holds On Update
    [Setup]    Start Product    packed=${True}
    ${address}=    Evaluate    {"meb1":0,"mb5":0x4c,"vb4":0x4c,"za1":0x1e0}[$PRODUCT]
    ${width}=    Evaluate    4 if $PRODUCT in ("mb5","vb4") else 1
    FOR    ${index}    IN RANGE    ${width}
        ${byte}=    Evaluate    int($index == 0)
        Execute Command    ${NV} Poke ${address + ${index}} ${byte}
    END
    ${before}=    Execute Command    sysbus ReadDoubleWord 0x08008000
    Establish Link
    IF    $FW_VERSION
        ${wire}=    Evaluate    "".join(f"{min(int(i),99):02d}" for i in $FW_VERSION.split(".")[1:])
        ${text}=    Host Text
        Should Contain    ${text}    mcu_version ${wire}
        Property Equals    91    5    "${FW_VERSION}+00000000"
    END
    Property Equals    2    1    true
    Host Run    550
    Register Equals    ${TIMER}    1    1
    Host Answer Polls With    update
    Host Run    1600
    Register Equals    ${TIMER}    0    1
    ${after}=    Execute Command    sysbus ReadDoubleWord 0x08008000
    Should Be Equal    ${before}    ${after}
    ${lines}=    Host Lines    model
    Length Should Be    ${lines}    1
