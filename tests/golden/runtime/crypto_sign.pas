// puy-test: random=1234567890123
program CryptoSign;

// Signatures of Puy.Crypto (docs/spec/stdlib/Puy.Crypto/README.md 11): the examples of RFC 8032
// for Ed25519, and keys and signatures made by another implementation (OpenSSL, through Python's
// cryptography) for every algorithm: reading their forms, verifying their signatures, signing
// with their keys and writing the keys back. The runner's source repeats the 8 bytes of the seed,
// so a generated Ed25519 key is fixed here.
uses
  System.SysUtils, Puy.Crypto;

const
  EdPem =
    '''
    -----BEGIN PRIVATE KEY-----
    MC4CAQAwBQYDK2VwBCIEIMbcik3cOZe8ThpU5S8ZfZmyQoOiIzpBNB+colfZIMmy
    -----END PRIVATE KEY-----
    ''';
  EdPub =
    '''
    -----BEGIN PUBLIC KEY-----
    MCowBQYDK2VwAyEA2e5AQl+fQQkdemSsWPYUcELIZ3VRl21dl0g+Y3r98Mo=
    -----END PUBLIC KEY-----
    ''';
  P256Sec1 =
    '''
    -----BEGIN EC PARAMETERS-----
    BggqhkjOPQMBBw==
    -----END EC PARAMETERS-----
    -----BEGIN EC PRIVATE KEY-----
    MHcCAQEEIIauf2cJeNdKEGTiFTdrqx3Btny6p+EmcI6qdyzAhhu3oAoGCCqGSM49
    AwEHoUQDQgAEnmoNeWLwmvfGV9x8qjgXk8eZVPQXg7hIRuBEyPDEjABmmy7Hp+w4
    4JMqODynqemLFzOvBgiBGdtXPGpDEUpmKA==
    -----END EC PRIVATE KEY-----
    ''';
  P256Pem =
    '''
    -----BEGIN PRIVATE KEY-----
    MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQghq5/Zwl410oQZOIV
    N2urHcG2fLqn4SZwjqp3LMCGG7ehRANCAASeag15YvCa98ZX3HyqOBeTx5lU9BeD
    uEhG4ETI8MSMAGabLsen7Djgkyo4PKep6YsXM68GCIEZ21c8akMRSmYo
    -----END PRIVATE KEY-----
    ''';
  P256Pub =
    '''
    -----BEGIN PUBLIC KEY-----
    MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEnmoNeWLwmvfGV9x8qjgXk8eZVPQX
    g7hIRuBEyPDEjABmmy7Hp+w44JMqODynqemLFzOvBgiBGdtXPGpDEUpmKA==
    -----END PUBLIC KEY-----
    ''';
  P384Pem =
    '''
    -----BEGIN PRIVATE KEY-----
    MIG2AgEAMBAGByqGSM49AgEGBSuBBAAiBIGeMIGbAgEBBDCR+3ordyypHTa51dOt
    qe/REbEII7se8+tvgOifoRIwDpF1d7jaXeeGP3Gorw7F3wqhZANiAARVTlw0a19F
    BtLPQICsynoewblvylpyG7PXnXu+rIpiNPx4ylK32maUhiaTltDftVaA1NaQubTL
    q8bm5W87X1cQtA70GHAPNOmIDUDROTo2q0uxbpVcmEFMttu8crzTzP8=
    -----END PRIVATE KEY-----
    ''';
  P384Pub =
    '''
    -----BEGIN PUBLIC KEY-----
    MHYwEAYHKoZIzj0CAQYFK4EEACIDYgAEVU5cNGtfRQbSz0CArMp6HsG5b8pachuz
    1517vqyKYjT8eMpSt9pmlIYmk5bQ37VWgNTWkLm0y6vG5uVvO19XELQO9BhwDzTp
    iA1A0Tk6NqtLsW6VXJhBTLbbvHK808z/
    -----END PUBLIC KEY-----
    ''';
  RsaPem =
    '''
    -----BEGIN PRIVATE KEY-----
    MIIEvgIBADANBgkqhkiG9w0BAQEFAASCBKgwggSkAgEAAoIBAQCmyHw3nn/A8c/G
    j24JZdKPrIydP+lMclh0Om53VziYBiie8At+GxaodBYBQ6t7nN5946tm3CXHaPrU
    Josq9rwhzBgEc7Ud+IhGDRzdm4S/LGhCx+LF8EpqAh9PpOhjLpraVfw8WXTxQ4Em
    Au13SxC6vhapIp1s5QS/OB6zCRXtr6e7gdrCFWKG66YIgRx6Nyhs4xLC7V+QcURd
    8AoJf1+/+jtn+rHH4KQXPPMTOuoj+eVdlG2x+Dgyw/4+Y0vSQCsKUS2EwW7359Q4
    DnOhvwQr8HC5cHG5OvG8dQiudVQ4To8QY3XFLpWW91h2KpteOrFYUqzK3G2dgvoi
    RzhF/xojAgMBAAECggEAA5IJLrui6oOCujJ53ZOjdVXxULB8kxljkWFq2f0xBfgj
    yHtFE7cKviJ2EiLbufK6xKEqGzKdUG6L6BzHH+1WS7bt0LKVbwXSDQXc11Wr+te9
    h6h1z1z8itZuyyqxmuX1hLUQiE419bBHRIQNh19BBW5qV8aY7irc9icCaTzJjmQK
    bXV6SDeV4w06aF7DgWmvnv+Bjrw0fK3JQg/gXdOhRzd4jYzdqmanNDp1wsLOX1KS
    1FLPICDv0bqDGTqcQDX+465mh+y89wyJuYTUJeljQNbKxmMCgZrit7HjbZTa8zOn
    7T20SUSbpkkcrYlXv+C0AkYNbxI5h16T+EQsZRkXiQKBgQDXOXCevgGohocw5bFn
    a3u8cYudbu6OU6ON6MsT31oNGgE+8CS5PyBHJVviMIWh/7yvp7vvHY/be2vgU0n+
    gSwcIK0vzFmZg8pjv+7ttY5OF6SG6IwECqw5Mzl7DzqwiJMGSvxEiJc3oYuGrazd
    6QazQIfouXJGkdhze2Dxx0acBwKBgQDGYZsLK7JFShZ18GtfoZUZBHEVq/zFCJGC
    qjetajEp/IHgurl3e1+LrYQCnOcSG6xN0I08idAx5dAHVv1MEnKOsqpWtFedSvfk
    geAV748y2EHEA0rPvIkwIMBduumHB2NhMdr2TiCYu3DAsgtIF4Pu89XEaQ+KMuB5
    XD6mmuoCBQKBgQDV5qKFQjYHtdw6vq34KRzLBtZJW20ASyPr8AeU8pBfIQ9H7Aez
    jIeZ7glJ3guSG8b9lOj1Fx5YdmuagWyy4tJiCh/Vt3T9W7wUMzdVTPHnrxu3cPtn
    MOxF1SE1qscbmED3KiNaQZ54jbdL3ORHkEc2c9Yfd9+ZP24uJ9sLsI/+lQKBgBgh
    n16IfjL3hCvshuMnIJ/ebnMYbLL7C9g9JHCvzjMxSAsyK4VhOIohHUHEHEeTni4J
    BGUszmqDbf62kjFCvTSmfxn07gNwLx9YvQ1uCplAvR8+10bVxEpacYv1RJrsRyZ3
    jg8QCd8KTfjir4Shd6cFeideMEm7Tpr0oZpalcSRAoGBAMiQYDIAY/cA5NiX0KCM
    X7nkWJ6P7rZ1cPJw4lchVgHxY+cafpTj7GmcplaP511liR+sGhWubD17l8R70wKz
    +8aE8/cX8ELwqwo7rb//rQFUwEJiLFVzCQTvwS8Y4Wys/3hDGWtteFBX/YFgNwdn
    hdeOnWGq4mc4fCb191CK8RU7
    -----END PRIVATE KEY-----
    ''';
  RsaPkcs1 =
    '''
    -----BEGIN RSA PRIVATE KEY-----
    MIIEpAIBAAKCAQEApsh8N55/wPHPxo9uCWXSj6yMnT/pTHJYdDpud1c4mAYonvAL
    fhsWqHQWAUOre5zefeOrZtwlx2j61CaLKva8IcwYBHO1HfiIRg0c3ZuEvyxoQsfi
    xfBKagIfT6ToYy6a2lX8PFl08UOBJgLtd0sQur4WqSKdbOUEvzgeswkV7a+nu4Ha
    whVihuumCIEcejcobOMSwu1fkHFEXfAKCX9fv/o7Z/qxx+CkFzzzEzrqI/nlXZRt
    sfg4MsP+PmNL0kArClEthMFu9+fUOA5zob8EK/BwuXBxuTrxvHUIrnVUOE6PEGN1
    xS6VlvdYdiqbXjqxWFKsytxtnYL6Ikc4Rf8aIwIDAQABAoIBAAOSCS67ouqDgroy
    ed2To3VV8VCwfJMZY5Fhatn9MQX4I8h7RRO3Cr4idhIi27nyusShKhsynVBui+gc
    xx/tVku27dCylW8F0g0F3NdVq/rXvYeodc9c/IrWbssqsZrl9YS1EIhONfWwR0SE
    DYdfQQVualfGmO4q3PYnAmk8yY5kCm11ekg3leMNOmhew4Fpr57/gY68NHytyUIP
    4F3ToUc3eI2M3apmpzQ6dcLCzl9SktRSzyAg79G6gxk6nEA1/uOuZofsvPcMibmE
    1CXpY0DWysZjAoGa4rex422U2vMzp+09tElEm6ZJHK2JV7/gtAJGDW8SOYdek/hE
    LGUZF4kCgYEA1zlwnr4BqIaHMOWxZ2t7vHGLnW7ujlOjjejLE99aDRoBPvAkuT8g
    RyVb4jCFof+8r6e77x2P23tr4FNJ/oEsHCCtL8xZmYPKY7/u7bWOThekhuiMBAqs
    OTM5ew86sIiTBkr8RIiXN6GLhq2s3ekGs0CH6LlyRpHYc3tg8cdGnAcCgYEAxmGb
    CyuyRUoWdfBrX6GVGQRxFav8xQiRgqo3rWoxKfyB4Lq5d3tfi62EApznEhusTdCN
    PInQMeXQB1b9TBJyjrKqVrRXnUr35IHgFe+PMthBxANKz7yJMCDAXbrphwdjYTHa
    9k4gmLtwwLILSBeD7vPVxGkPijLgeVw+pprqAgUCgYEA1eaihUI2B7XcOr6t+Ckc
    ywbWSVttAEsj6/AHlPKQXyEPR+wHs4yHme4JSd4LkhvG/ZTo9RceWHZrmoFssuLS
    Ygof1bd0/Vu8FDM3VUzx568bt3D7ZzDsRdUhNarHG5hA9yojWkGeeI23S9zkR5BH
    NnPWH3ffmT9uLifbC7CP/pUCgYAYIZ9eiH4y94Qr7IbjJyCf3m5zGGyy+wvYPSRw
    r84zMUgLMiuFYTiKIR1BxBxHk54uCQRlLM5qg23+tpIxQr00pn8Z9O4DcC8fWL0N
    bgqZQL0fPtdG1cRKWnGL9USa7Ecmd44PEAnfCk344q+EoXenBXonXjBJu06a9KGa
    WpXEkQKBgQDIkGAyAGP3AOTYl9CgjF+55Fiej+62dXDycOJXIVYB8WPnGn6U4+xp
    nKZWj+ddZYkfrBoVrmw9e5fEe9MCs/vGhPP3F/BC8KsKO62//60BVMBCYixVcwkE
    78EvGOFsrP94QxlrbXhQV/2BYDcHZ4XXjp1hquJnOHwm9fdQivEVOw==
    -----END RSA PRIVATE KEY-----
    ''';
  RsaPub =
    '''
    -----BEGIN PUBLIC KEY-----
    MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEApsh8N55/wPHPxo9uCWXS
    j6yMnT/pTHJYdDpud1c4mAYonvALfhsWqHQWAUOre5zefeOrZtwlx2j61CaLKva8
    IcwYBHO1HfiIRg0c3ZuEvyxoQsfixfBKagIfT6ToYy6a2lX8PFl08UOBJgLtd0sQ
    ur4WqSKdbOUEvzgeswkV7a+nu4HawhVihuumCIEcejcobOMSwu1fkHFEXfAKCX9f
    v/o7Z/qxx+CkFzzzEzrqI/nlXZRtsfg4MsP+PmNL0kArClEthMFu9+fUOA5zob8E
    K/BwuXBxuTrxvHUIrnVUOE6PEGN1xS6VlvdYdiqbXjqxWFKsytxtnYL6Ikc4Rf8a
    IwIDAQAB
    -----END PUBLIC KEY-----
    ''';
  RsaPkcs1Pub =
    '''
    -----BEGIN RSA PUBLIC KEY-----
    MIIBCgKCAQEApsh8N55/wPHPxo9uCWXSj6yMnT/pTHJYdDpud1c4mAYonvALfhsW
    qHQWAUOre5zefeOrZtwlx2j61CaLKva8IcwYBHO1HfiIRg0c3ZuEvyxoQsfixfBK
    agIfT6ToYy6a2lX8PFl08UOBJgLtd0sQur4WqSKdbOUEvzgeswkV7a+nu4HawhVi
    huumCIEcejcobOMSwu1fkHFEXfAKCX9fv/o7Z/qxx+CkFzzzEzrqI/nlXZRtsfg4
    MsP+PmNL0kArClEthMFu9+fUOA5zob8EK/BwuXBxuTrxvHUIrnVUOE6PEGN1xS6V
    lvdYdiqbXjqxWFKsytxtnYL6Ikc4Rf8aIwIDAQAB
    -----END RSA PUBLIC KEY-----
    ''';
  Rsa1024Pem =
    '''
    -----BEGIN PRIVATE KEY-----
    MIICdwIBADANBgkqhkiG9w0BAQEFAASCAmEwggJdAgEAAoGBAMCPJuMnO9J0uGfw
    TQa6HuChtJP5BURr2teLGhiIOlbBE5llhju0pYhUm8qYNwnP7CFEdzLFsJ4KqAij
    7R3Ai3QqnTIPw5mO/Uhlg30NWsUrkLc2iZVMY5NdtqLYSlvl4zgxbi4TUwI/UQ8j
    cfFHTDT3GCOvKqHndhivJbM5owQtAgMBAAECgYEAh2HeSGSkNaJkqIcV0L34yZxH
    dqXlIybldRfSoB7fTXFwEzCDAOVQYJqD8hu0zoxGC1m0qJi/RU5et7xxELL4F9q6
    iLi/5Vox0G5+3inaMESFtBAKNmqYXMO6fRCBtrjpZq6Ge33oD5iNQnGEg1dUrgbQ
    O+oNOKLOArOQxXEsRM0CQQDr8dJkHua3T4G0ris7FD0JXy7bJwbmH3AUOhoNVpzu
    UGVHlcxaPV1W+eUKaqHsQ+wpLLq+i2D4TY20WIVZ4ScXAkEA0O1CQu1z6P145/w2
    gpLsyq6xbuxyLppHxEbBFG4sxVBjc3hPB91IO0H/Fci9cmwzNK4sksPli3cHTR7y
    Ego5WwJAYK7D/sDm28DZrpccIeZmKHv3cFgqrIu/WpqAaGzQe5s4FUBd77BrmiNm
    ZoFRfsZKdIjesQveHYFyCq+nXTA02wJBAJw4jE9XFlClF37/jBLeoch8D5iNnGNU
    YU1WSpFoQHnZvkNdNlr/Dz+f/YjgbSfd1/wQMKwdZsp92ivEc+UhV/kCQBo4FYPQ
    BMe9qNilKH3rfMntaCbpxV4bpmEY8v1yA+b/UEcjUcjqfc6OktN4HQxQl9mqTU1r
    mKy48SDNf0GJDB4=
    -----END PRIVATE KEY-----
    ''';
  EdSig =
    '''
    fa2b0ba27e12df3098942452665edeac14b125fdccfc63a06d2f56d5b1dbb45c
    c6a607f6b33fe818ccdc1c590e88830f248d94088c10f1da736854a607b1800d
    ''';
  P256Sig =
    '''
    9ca97968ffb802fca33d952ab18bb61bfa88e4f4b33c414b063ef209969da2ca
    bd3e09f3ae9805f83c7beb45fa70a7a8bded4d0251bde88512cde4ad3381ac7c
    ''';
  P384Sig =
    '''
    d54615cc2ffaec2cb5e96f8e4c6e6fc330808d2eec126e48a638256681065796
    294281e8d6f404e4eae0d9492add215b82d9825c36bfe18a2b9cdfd0330d7311
    641b73f06ec8f26506cd9d1c80ea6c36cdcb70588b96fff0715226fe2c476eb4
    ''';
  RsaSha256Sig =
    '''
    9364c7bcb7c4c4ec7f7ee41395785ecd1f014a8e195b5bddf4ccbf5dd275359d
    b1e72872efa4e1b5784c66cd018612525d845aea2fb26ad9bd5a334a185723ff
    26c63585c03d7ccb871c204502f2a4ecf8c25df0c6da7d24f73ec3b224151063
    6a84426657f2b2c6b8b9b58b13d3d8ad5530c9d36753c8ada170da2bedbcbedc
    f637c509cd357c11cef88ae9007bfa856a93fc782734aa24246b7b6aa17009a3
    a7194858df73e6d67b16a081ebd6fa36c37901a2a31db8b1630d7ead98a167ec
    3ed7b9a6bf1344135fa5fe25e548cd04ca92b238a53253bae7db2eb6c2f5c6fa
    18448eb2f5d8738e8d1e3b8d35c10d17e334e64b291a5986ffda5270ff7bc4b1
    ''';
  RsaSha384Sig =
    '''
    4cbf48ef93887883c2025c86ae3faaa84fb4e854e3572e1bdb1476bc501fdb3f
    4e8e303e7c217496cef461e85737b396c0357e7a12c576f46d5c7c4811dfedba
    d0b32307b078fbde936ccf349e39497134121893943c2f7d6687d4d70da89f48
    747c7245da1171c26ef94dde06c29105270861f289acfa316b26b50bf0d6333e
    4664b13def1c6b7229324043ee71f806aac1cc155c74a72e7c46c95a6a0c56f3
    449d043e45d09d8207865528e1f2c7cb5079e248d5c37bc81d8ceaaef716d1e0
    598c635e2314ed30ab85e38ad60771b9e351f4353a90db1ae5cc4288e6837f97
    4ebf7e938c9ed429601fa03d78100613c6f31b5285c7b65f52df70363c78ffab
    ''';
  RsaSha512Sig =
    '''
    06409dcff369ad244d59eecdbd4cdf3cf285ab4824b5f5d20c5485c6af9ccef4
    f76592594fd45c91e1364b36d9788a35d28edaee95bdd3e733d0c9974d498068
    2679a7fb765811a591cc028a17bd39435a3d6caf586d750b7550f864d4f61777
    a9ac36fce921e025d8e169178b72ecc513f87a4ff8a414bff374130e08f51051
    435a5060f3363ff8aaaa34355edf9c1800c26063452797bcfce860e707b1f497
    749204501800982099e6dd40d5db87136f9af9c8724d9ec9d9179ac9b8956fde
    1c1540d5eb6904f575b7755461f25b8ac3505253c11962633cc9ec8c393a7e4a
    b1be0db1beef39d68c73c957e927b9a1c1b031fd36a68f849c2763181b52e2a5
    ''';
  RsaPssSig =
    '''
    38d952959c8fdbb53dc47cc0475c47e9fc7249b7cf80e32298504aa64ae0a5ed
    aeba1399007aa87e5efba7bae24a4ed99fee8ec8a6e3da8f916c24bb17851324
    0434ec15828f5471578bcc606c99f38bc491e2295af7459d3e58988b7b36458c
    8feb2322e1e3268b2138ff53d92e1f96e0fd387a6c5c4a3c0362692f388c4043
    231011b8f56ed5ae807814e10c134fe5008d0e350273be50a785e661e14be122
    fed7f26a84e81f84dacdebd0e05d21c042045a83d82e483761d673dfdf807136
    b9b2d5d9ac0a413e82a46a7af12e43e4d0480f5e8930e08d692f1d767483ddda
    f310b35de3b59ac2cef910adac8ce5d1103384b10ac5b30c252cb4d6ccf10977
    ''';

  RsaPss384Sig =
    '''
    1178602947f81adc3847db5c173181dc1aed38107cc3420fb073fddb4a1083ac
    823fe25590f0266259c28934619ccead3210b336e038a1bfb0dbe3a365704e5a
    c1ff6cf1169a02b98d191ba3a859e498f107ecd24f36eb28698ba9e4d5e6e794
    ceea124b786f9a67c59187661d509d276f97992766230fe5c2b6503e4bd7a81a
    ea786922a9764715a33e5db7beec7244b0988619c1769fa48c717de37d0ad924
    999d0fb0b2ce6aca38a56d7fc451229a2adbc57eb5a5422ca211d6ab7489a26d
    a23b5dbb87df3379deb44123413736fa0ad9052b9ce5c68af09c22fc47584522
    52c797ebac79c57fa1cacb7814ffade816f1aa8090831d45cad73d9e1229b519
    ''';
  RsaPss512Sig =
    '''
    8305196752ea9b342be2cc7adf9b83179c05644242bf7d6137cfa835563154ac
    89640896f689605f54253954dc9795b894e27c8c038baa747e482812034ecbcc
    815f1b1821c7335ce5bb22a34a2474748d0d382d6c03b50f53fb74a2b5df7b81
    f5b16f46b56cc6e7dd572187a5c11853e1436b8f33caf4c670d0652b4f320eca
    95950325bc97ea25e1bea633fefe9bac7d773e4f1dccfcfcc9c2c5eef6dd82a3
    7ac34bbef946cc2b1019c65fc813c920044d1143e2df1a0c4bf49db3adc96df7
    16f12d86aeab1055ccc3253cdbc2cd1d6480cd985b076b3b01ba0afafc42f5a1
    1eff181ab6ad95ef0c8ab08e0621c4cc65b8dc787fc6db1b84ac12f79019b24b
    ''';
  RsaE3Pem =
    '''
    -----BEGIN PRIVATE KEY-----
    MIIEvgIBADANBgkqhkiG9w0BAQEFAASCBKgwggSkAgEAAoIBAQDmr0enzWCuAx53
    w7dXZmheS2ybQ8jRATQx3qnXpCrhCGm0AYum+kjNa8J0vP6QH/8SnWDGbAlnMrOw
    iZ91gn47zmxvsJRHcWFvYjnBVVyYdo4ZDetPuwkhJOXVRtJ7dNkRGZ/bBT24GtvR
    JEzKcyF/2J0hCQQjmWjwHLGY66GJr6MzQ4LMov5I9ORJPMQ9V1RciDkNs07Prh2/
    90mRCBiHUaAnjGaes+e8suaPj44NV+uCbsUfyi+AdMOKVZRX+4XVgWjbTmM2ziVz
    fDLBqmU0H8YrMsYl0xbjJgjdNrswSrafFSL1GHvajDNxWVgZzDDA9hYxXeu08JP3
    aWyNsAQPAgEDAoIBAQCZyi/FM5XJV2mlLSTk7vA+3PMSLTCLViLL6caPwsdAsEZ4
    AQfEptsznSxN01RgFVS3E5XZnVuaIc0gW7+jrFQn3vL1IGLaS5ZKQXvWOOhlpF67
    Xpzf0gYWGJk42eGnoztgu7/nWNPQEefgwt3cTMD/5b4WBgLCZkX1aHZl8muxHn3S
    55VQLDmyXrdfKSLuaPwILJjg+BmSsnSPP9rKvYok9JDAruvr4CKflrwMQU9kYUJI
    85JSRqxPlYzWAljpI8lKgn8EXm+n5vSCXsD2eupsGCIJzlK6qXA86joEqw7YD6Zs
    atIxtmT6a/vYh+6+IOOjEMnNSSkcBbHx6XhjvAIrAoGBAP2PHIhb0/J6KxHWY6Cu
    ECA/dt8saMSU8PPU4epy7QklyC3pwDXzxT6c33fT5drCP0pFAw4sUBT9lYtJTRBK
    ILIPvnGV7KIkkeqEQ64EcZmfF2qK/Lflt0UDhIt3oqP5Ou16FlnBI4PWXgsxZFYE
    qKBwjndDpmtxRkPxzdJjcBVvAoGBAOjny5p4jLVDO79kG28pqboQznSP1mPesXsU
    NZbt/sAqGpkcxc7JHnUwcVSpR7w0hr3P/lt4EBgLfuUABP6wJSXV/zi+1BmWYcwr
    qmNLgGvy5CiRgJIoHamEQiZek4Dy+E+CXo3pY2CMjC57KRv38jrbznA5ycKZocUa
    vWWUpethAoGBAKkKEwWSjUxRcgvkQmsetWrU+eodmy24oKKN6/Gh81tuhXPxKs6i
    g38TP6U37pHW1NwuAgly4A3+Y7Iw3grcFcwKfvZj8xbDC/GtgnQC9mZqD5xcqHqZ
    JNitAwelFxf7fJ5RZDvWF605lAd2QuQDGxWgXvotGZz2Ltf2iTbs9WOfAoGBAJtF
    Mmb7CHjXfSpCvPTGcSa13vhf5EKUdlINeQ9JVIAcEbtog98wvvjK9jhw2n14WdPf
    /uelYBAHqe4AA1R1bhk5VNB/OBEO691ycZeHqvKh7XBhAGFwE8ZYLBmUYlX3UDUB
    lF6bl5WzCB78xhKlTCc9NErRMSxma9i8fkO4bpzrAoGBAOqjn1PNzNpuEfGTMEgb
    PXbHV0vebXvNE35mf9UnSSbUPFj/jFMpvWnZoIV+6kVf0RPixPhrYNbJkFhQwB0v
    HMvNniQlXONri1iE2U7cbAR7IPVEPdsinyey9kxB2BT3hcCncWPV2Vw1Atzqkh5i
    zcIIIqzCZjCiFuijUBTgaOiP
    -----END PRIVATE KEY-----
    ''';
  RsaRaw =
    '''
    3082010a0282010100a6c87c379e7fc0f1cfc68f6e0965d28fac8c9d3fe94c72
    58743a6e7757389806289ef00b7e1b16a874160143ab7b9cde7de3ab66dc25c7
    68fad4268b2af6bc21cc180473b51df888460d1cdd9b84bf2c6842c7e2c5f04a
    6a021f4fa4e8632e9ada55fc3c5974f143812602ed774b10babe16a9229d6ce5
    04bf381eb30915edafa7bb81dac2156286eba608811c7a37286ce312c2ed5f90
    71445df00a097f5fbffa3b67fab1c7e0a4173cf3133aea23f9e55d946db1f838
    32c3fe3e634bd2402b0a512d84c16ef7e7d4380e73a1bf042bf070b97071b93a
    f1bc7508ae7554384e8f106375c52e9596f758762a9b5e3ab15852accadc6d9d
    82fa22473845ff1a230203010001
    ''';
  Message = 'Puy signs this message.';

function Hex(const Bytes: TBytes): string;
begin
  Result := '';
  for var B in Bytes do
    Result := Result + IntToHex(B, 2).ToLower;
end;

// The bytes of hexadecimal text; line breaks are skipped
function FromHex(const S: string): TBytes;
begin
  var Digits := S.Replace(#10, '');
  SetLength(Result, Length(Digits) div 2);
  for var I := 0 to High(Result) do
    Result[I] := StrToInt('$' + Copy(Digits, 2 * I + 1, 2));
end;

function Utf8(const S: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes(S);
end;

// The PKCS#8 of an Ed25519 key with the seed Seed (RFC 8410 10.3)
function Ed25519Pkcs8(const Seed: string): TBytes;
begin
  Result := FromHex('302e020100300506032b657004220420' + Seed);
end;

procedure Rfc8032(const Name, Secret, Public, Msg, Signature: string);
begin
  var Key := TSigningKey.FromPkcs8(TSignatureAlgorithm.saEd25519, Ed25519Pkcs8(Secret));
  var Sig := Key.Sign(FromHex(Msg));
  var Pub := TVerifyingKey.FromRaw(TSignatureAlgorithm.saEd25519, FromHex(Public));
  WriteLn(Name, ': signature ', Hex(Sig) = Signature, ', public key ',
    Hex(Key.PublicKey.ExportSpki) = '302a300506032b6570032100' + Public, ', verified ',
    Pub.Verify(FromHex(Msg), Sig));
end;

// Reads the external key pair of Algorithm, verifies the external signature, signs and checks
// what the key writes back
procedure External(const Name: string; Algorithm: TSignatureAlgorithm;
  const Pem, PubPem, Signature: string; Deterministic: Boolean);
begin
  WriteLn(Name);
  var Key := TSigningKey.FromPem(Algorithm, Pem);
  var Pub := TVerifyingKey.FromPem(Algorithm, PubPem);
  var Msg := Utf8(Message);
  WriteLn('  external signature verified: ', Pub.Verify(Msg, FromHex(Signature)));
  var Sig := Key.Sign(Msg);
  WriteLn('  signature length: ', Length(Sig));
  WriteLn('  own signature verified: ', Pub.Verify(Msg, Sig), ' ',
    Key.PublicKey.Verify(Msg, Sig));
  if Deterministic then
    WriteLn('  same as the external signature: ', Hex(Sig) = Signature.Replace(#10, ''));
  WriteLn('  other message: ', Pub.Verify(Utf8(Message + '!'), Sig));
  var Bad := Copy(Sig);
  Bad[High(Bad)] := Bad[High(Bad)] xor 1;
  WriteLn('  altered signature: ', Pub.Verify(Msg, Bad));
  WriteLn('  short signature: ', Pub.Verify(Msg, Copy(Sig, 0, Length(Sig) - 1)));
  WriteLn('  empty signature: ', Pub.Verify(Msg, nil));
  WriteLn('  public key written back: ', Key.PublicKey.ExportPem = PubPem + #10, ' ',
    Pub.ExportPem = PubPem + #10);
  WriteLn('  SPKI round trip: ',
    TVerifyingKey.FromSpki(Algorithm, Pub.ExportSpki).Verify(Msg, Sig));
  WriteLn('  PKCS#8 round trip: ',
    TSigningKey.FromPkcs8(Algorithm, Key.ExportPkcs8).PublicKey.Verify(Msg, Sig));
end;

procedure Fails(const What: string; P: TProc);
begin
  try
    P();
    WriteLn(What, ': no exception');
  except
    on E: Exception do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  // RFC 8032 7.1: TEST 1, TEST 2, TEST 3 and TEST SHA(abc)
  Rfc8032('TEST 1',
    '9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60',
    'd75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a', '',
    'e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b');
  Rfc8032('TEST 2',
    '4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb',
    '3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c', '72',
    '92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00');
  Rfc8032('TEST 3',
    'c5aa8df43f9f837bedb7442f31dcb7b166d38535076f094b85ce3a2e0b4458f7',
    'fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025', 'af82',
    '6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a');
  Rfc8032('TEST SHA(abc)',
    '833fe62409237b9d62ec77587520911e9a759cec1d19755b7da901b96dca3d42',
    'ec172b93ad5e563bf4932c70e1245034c35467ef2efd4d64ebf819683467e2bf',
    'ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f',
    'dc2a4459e7369633a52b1bf277839a00201009a3efbf3ecb69bea2186c26b58909351fc9ac90b3ecfdfbc7c66431e0303dca179c138ac17ad9bef1177331a704');

  // Keys and signatures of another implementation
  External('Ed25519', TSignatureAlgorithm.saEd25519, EdPem, EdPub, EdSig, True);
  External('ECDSA P-256', TSignatureAlgorithm.saEcdsaP256Sha256, P256Pem, P256Pub, P256Sig, False);
  External('ECDSA P-384', TSignatureAlgorithm.saEcdsaP384Sha384, P384Pem, P384Pub, P384Sig, False);
  External('RSA PKCS#1 v1.5 SHA-256', TSignatureAlgorithm.saRsaPkcs1Sha256, RsaPem, RsaPub,
    RsaSha256Sig, True);
  External('RSA PKCS#1 v1.5 SHA-384', TSignatureAlgorithm.saRsaPkcs1Sha384, RsaPem, RsaPub,
    RsaSha384Sig, True);
  External('RSA PKCS#1 v1.5 SHA-512', TSignatureAlgorithm.saRsaPkcs1Sha512, RsaPem, RsaPub,
    RsaSha512Sig, True);
  External('RSA PSS SHA-256', TSignatureAlgorithm.saRsaPssSha256, RsaPem, RsaPub, RsaPssSig,
    False);
  External('RSA PSS SHA-384', TSignatureAlgorithm.saRsaPssSha384, RsaPem, RsaPub, RsaPss384Sig,
    False);
  External('RSA PSS SHA-512', TSignatureAlgorithm.saRsaPssSha512, RsaPem, RsaPub, RsaPss512Sig,
    False);

  // The private keys are written back as they were read; the older forms become PKCS#8
  WriteLn('PKCS#8 written back: ',
    TSigningKey.FromPem(TSignatureAlgorithm.saEd25519, EdPem).ExportPem = EdPem + #10, ' ',
    TSigningKey.FromPem(TSignatureAlgorithm.saEcdsaP256Sha256, P256Pem).ExportPem = P256Pem + #10,
    ' ',
    TSigningKey.FromPem(TSignatureAlgorithm.saEcdsaP384Sha384, P384Pem).ExportPem = P384Pem + #10,
    ' ',
    TSigningKey.FromPem(TSignatureAlgorithm.saRsaPssSha512, RsaPem).ExportPem = RsaPem + #10);
  WriteLn('SEC1 as PKCS#8: ',
    TSigningKey.FromPem(TSignatureAlgorithm.saEcdsaP256Sha256, P256Sec1).ExportPem = P256Pem + #10);
  WriteLn('PKCS#1 as PKCS#8: ',
    TSigningKey.FromPem(TSignatureAlgorithm.saRsaPkcs1Sha256, RsaPkcs1).ExportPem = RsaPem + #10);
  var Pkcs1Pub := TVerifyingKey.FromPem(TSignatureAlgorithm.saRsaPkcs1Sha256, RsaPkcs1Pub);
  WriteLn('RSA PUBLIC KEY: ', Pkcs1Pub.ExportPem = RsaPub + #10, ' ',
    Pkcs1Pub.Verify(Utf8(Message), FromHex(RsaSha256Sig)));
  var Raw := TVerifyingKey.FromRaw(TSignatureAlgorithm.saRsaPssSha256, FromHex(RsaRaw));
  WriteLn('RSA raw: ', Raw.ExportPem = RsaPub + #10, ' ',
    Raw.Verify(Utf8(Message), FromHex(RsaPssSig)), ' ',
    Raw.Algorithm = TSignatureAlgorithm.saRsaPssSha256);
  // A signature of another algorithm with the same key
  WriteLn('PSS signature as PKCS#1 v1.5: ',
    TVerifyingKey.FromPem(TSignatureAlgorithm.saRsaPkcs1Sha256, RsaPub)
      .Verify(Utf8(Message), FromHex(RsaPssSig)));

  // Generated keys: the Ed25519 seed is the runner's fixed bytes
  var Ed := TSigningKey.Generate(TSignatureAlgorithm.saEd25519);
  WriteLn('generated Ed25519: ', Hex(Ed.ExportPkcs8));
  WriteLn('  public key: ', Hex(Ed.PublicKey.ExportSpki));
  WriteLn('  signature: ', Hex(Ed.Sign(Utf8(Message))));
  Write(Ed.PublicKey.ExportPem);
  var Curves: TArray<TSignatureAlgorithm> := [TSignatureAlgorithm.saEcdsaP256Sha256,
    TSignatureAlgorithm.saEcdsaP384Sha384];
  for var A in Curves do
  begin
    var Key := TSigningKey.Generate(A);
    var Sig := Key.Sign(Utf8(Message));
    WriteLn('generated ', Ord(A), ': signature length ', Length(Sig), ', verified ',
      Key.PublicKey.Verify(Utf8(Message), Sig), ', PKCS#8 length ', Length(Key.ExportPkcs8),
      ', SPKI length ', Length(Key.PublicKey.ExportSpki));
  end;

  // Keys that are not read
  Fails('RSA generated', procedure
    begin
      TSigningKey.Generate(TSignatureAlgorithm.saRsaPssSha256);
    end);
  Fails('Ed25519 key as ECDSA', procedure
    begin
      TSigningKey.FromPem(TSignatureAlgorithm.saEcdsaP256Sha256, EdPem);
    end);
  Fails('P-256 key as P-384', procedure
    begin
      TSigningKey.FromPem(TSignatureAlgorithm.saEcdsaP384Sha384, P256Sec1);
    end);
  Fails('RSA PKCS#1 key as Ed25519', procedure
    begin
      TSigningKey.FromPem(TSignatureAlgorithm.saEd25519, RsaPkcs1);
    end);
  Fails('EC key as RSA', procedure
    begin
      TSigningKey.FromPem(TSignatureAlgorithm.saRsaPkcs1Sha256, P256Sec1);
    end);
  Fails('RSA of 1024 bits', procedure
    begin
      TSigningKey.FromPem(TSignatureAlgorithm.saRsaPkcs1Sha256, Rsa1024Pem);
    end);
  // ring refuses public exponents below 65537 with the reason it gives for sizes
  Fails('RSA with the exponent 3', procedure
    begin
      TSigningKey.FromPem(TSignatureAlgorithm.saRsaPkcs1Sha256, RsaE3Pem);
    end);
  Fails('public key as private', procedure
    begin
      TSigningKey.FromPem(TSignatureAlgorithm.saEd25519, EdPub);
    end);
  Fails('private key as public', procedure
    begin
      TVerifyingKey.FromPem(TSignatureAlgorithm.saEd25519, EdPem);
    end);
  Fails('no PEM', procedure
    begin
      TSigningKey.FromPem(TSignatureAlgorithm.saEd25519, 'not a key');
    end);
  Fails('encrypted', procedure
    begin
      TSigningKey.FromPem(TSignatureAlgorithm.saEd25519,
        '-----BEGIN ENCRYPTED PRIVATE KEY-----'#10'AAAA'#10'-----END ENCRYPTED PRIVATE KEY-----');
    end);
  Fails('empty PKCS#8', procedure
    begin
      TSigningKey.FromPkcs8(TSignatureAlgorithm.saEd25519, nil);
    end);
  Fails('short Ed25519 seed', procedure
    begin
      TSigningKey.FromPkcs8(TSignatureAlgorithm.saEd25519,
        FromHex('302d020100300506032b657004210420' + StringOfChar('0', 62)));
    end);
  Fails('SPKI as PKCS#8', procedure
    begin
      TSigningKey.FromPkcs8(TSignatureAlgorithm.saEd25519,
        TVerifyingKey.FromPem(TSignatureAlgorithm.saEd25519, EdPub).ExportSpki);
    end);
  Fails('Ed25519 SPKI as RSA', procedure
    begin
      TVerifyingKey.FromSpki(TSignatureAlgorithm.saRsaPkcs1Sha256,
        TVerifyingKey.FromPem(TSignatureAlgorithm.saEd25519, EdPub).ExportSpki);
    end);
  Fails('Ed25519 raw of 31 bytes', procedure
    begin
      TVerifyingKey.FromRaw(TSignatureAlgorithm.saEd25519, FromHex(StringOfChar('0', 62)));
    end);
  Fails('compressed P-256 point', procedure
    begin
      TVerifyingKey.FromRaw(TSignatureAlgorithm.saEcdsaP256Sha256,
        FromHex('02' + StringOfChar('0', 64)));
    end);
  Fails('RSA raw that is not DER', procedure
    begin
      TVerifyingKey.FromRaw(TSignatureAlgorithm.saRsaPkcs1Sha256, Utf8('RSA'));
    end);
end.
