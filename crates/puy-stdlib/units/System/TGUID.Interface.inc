// ===== TGUID (docs/spec/stdlib/System/TGUID.md) =====

type
  // A GUID (a UUID): 16 bytes held as D1 to D4. D1 to D3 are numbers, written first in the text
  // form; D4 holds the last 8 bytes in written order.
  TGUID = record
    D1: Cardinal;
    D2: Word;
    D3: Word;
    D4: array[0..7] of Byte;
    class function Create(const S: string): TGUID; overload; static;
    class function Create(const B: TArray<Byte>): TGUID; overload; static;
    class function Create(const B: TArray<Byte>; BigEndian: Boolean): TGUID; overload; static;
    // The GUID written as Create(S) takes it, or False for any other text (Puy only).
    class function TryParse(const S: string; out Value: TGUID): Boolean; static;
    class function NewGuid: TGUID; static;
    class function Empty: TGUID; static;
    function ToByteArray: TArray<Byte>;
    function ToString: string;
    // The same value for equal GUIDs (a key of TDictionary; Puy only).
    function GetHashCode: Int64;
    class operator Equal(const Left, Right: TGUID): Boolean;
    class operator NotEqual(const Left, Right: TGUID): Boolean;
  end;
