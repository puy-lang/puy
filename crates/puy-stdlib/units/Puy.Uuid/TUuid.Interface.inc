// ===== TUuid (docs/spec/stdlib/Puy.Uuid/README.md) =====

type
  // The functions on UUIDs held as TGUID. The text form is RFC 9562's: lowercase, 8-4-4-4-12,
  // without braces; the bytes are in RFC 9562's order (big-endian).
  TUuid = record
  public
    // A version 4 UUID: 122 random bits.
    class function NewV4: TGUID; static;
    // A version 7 UUID: the Unix time in milliseconds, then 74 bits that keep the UUIDs made in
    // one isolate in order.
    class function NewV7: TGUID; static;
    // Reads 8-4-4-4-12 hexadecimal digits of either case, bare or in braces. EConvertError for
    // any other text.
    class function Parse(const S: string): TGUID; static;
    class function TryParse(const S: string; out Value: TGUID): Boolean; static;
    class function ToString(const Value: TGUID): string; static;
    class function ToBytes(const Value: TGUID): TBytes; static;
    // EArgumentException unless Bytes holds 16 bytes.
    class function FromBytes(const Bytes: TBytes): TGUID; static;
    // The version bits (the high 4 bits of D3).
    class function Version(const Value: TGUID): Integer; static;
    // The time of a version 7 UUID; EArgumentException for another version.
    class function Timestamp(const Value: TGUID): TInstant; static;
    // All bits 0 (call it as TUuid.&Nil: nil is a reserved word).
    class function &Nil: TGUID; static;
    // All bits 1.
    class function Max: TGUID; static;
  end;
