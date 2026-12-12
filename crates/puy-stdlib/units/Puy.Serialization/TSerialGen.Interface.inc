type
  // What the code the compiler generates for SerialWrite<T> and SerialRead<T> calls
  // (docs/spec/stdlib/Puy.Serialization/README.md 7.1): the checks of the values read, the
  // texts of the errors, the names of the members and of the enumeration values chosen at run
  // time, kept here so that the path through RTTI (M5-180) says the same. Not meant to be
  // called by hand.
  TSerialGen = class sealed
  public
    // The naming and the format the names of the members are chosen by
    class function WriterNaming(const W: TSerialWriter): TSerialNaming; static;
    class function WriterFormat(const W: TSerialWriter): TSerialFormat; static;
    class function OmitDefaults(const W: TSerialWriter): Boolean; static;
    class function ReaderNaming(const R: TSerialReader): TSerialNaming; static;
    class function ReaderFormat(const R: TSerialReader): TSerialFormat; static;
    // The name of the naming Naming among the five spellings of a member's name
    class function Choose(
      Naming: TSerialNaming;
      const AsDeclared, Camel, Snake, Kebab, UpperSnake: string
    ): string; static;
    // The name of the ordinal Ord among Names (the names of Low, Low + 1, … separated by
    // commas; an empty one has no name and is written in decimal)
    class function EnumText(
      Ord: Int64;
      const Names: string;
      Low: Int64;
      AsOrdinal: Boolean
    ): string; static;
    class procedure WriteEnum(
      const W: TSerialWriter;
      Ord: Int64;
      const Names: string;
      Low: Int64;
      AsOrdinal: Boolean
    ); static;
    class procedure WriteChar(const W: TSerialWriter; V: Char); static;
    class procedure WriteUtf8(const W: TSerialWriter; const V: UTF8String); static;
    class procedure WriteTimeSpan(const W: TSerialWriter; const V: TTimeSpan); static;
    class procedure WriteGuid(const W: TSerialWriter; const V: TGUID); static;
    // ESerializationError for an instance whose class is neither the declared one nor listed
    // in its [SerialSubtypes] (Listed: whether the declared type has the attribute)
    class procedure Unlisted(
      const W: TSerialWriter;
      const Actual, Declared: string;
      Listed: Boolean
    ); static;

    class function ReadInt(
      const R: TSerialReader;
      Low, High: Int64;
      const TypeName: string;
      out V: Int64
    ): Boolean; static;
    class function ReadChar(const R: TSerialReader; out V: Char): Boolean; static;
    class function ReadUtf8(const R: TSerialReader; out V: UTF8String): Boolean; static;
    class function ReadTimeSpan(const R: TSerialReader; out V: TTimeSpan): Boolean; static;
    class function ReadGuid(const R: TSerialReader; out V: TGUID): Boolean; static;
    class function ReadEnum(
      const R: TSerialReader;
      const Names: string;
      Low, High: Int64;
      const TypeName: string;
      AsOrdinal: Boolean;
      out V: Int64
    ): Boolean; static;
    // Whether the key Name read is the key Key of a member (as Options.CaseInsensitiveKeys says)
    class function KeyIs(const R: TSerialReader; const Name, Key: string): Boolean; static;
    // A key no member has: an error when Deny or Options.UnknownKeys say so; the value skipped
    class procedure UnknownKey(const R: TSerialReader; const Name: string; Deny: Boolean); static;
    // The error of a [Required] member whose key the object at Path does not have
    class procedure Missing(const R: TSerialReader; const Path, Key: string); static;
    // The error of a static array whose length is not Expected
    class procedure WrongLength(const R: TSerialReader; Expected, Found: Int64); static;
    // The errors of the type key of [SerialSubtypes]; the object is skipped
    class procedure UnknownSubtype(const R: TSerialReader; const Value, TypeName: string); static;
    class procedure MissingTypeKey(const R: TSerialReader; const Key, TypeName: string); static;
    // A key of a dictionary read as an integer or an enumeration value
    class function DictKeyInt(
      const R: TSerialReader;
      const Name: string;
      Low, High: Int64;
      const DictName: string;
      out V: Int64
    ): Boolean; static;
    class function DictKeyUInt(
      const R: TSerialReader;
      const Name, DictName: string;
      out V: UInt64
    ): Boolean; static;
    // The text of a UInt64 key of a dictionary
    class function UIntText(V: UInt64): string; static;
    class function DictKeyEnum(
      const R: TSerialReader;
      const Name, Names: string;
      Low, High: Int64;
      const DictName: string;
      AsOrdinal: Boolean;
      out V: Int64
    ): Boolean; static;
  end;

// Writes V with W, and reads V with R (docs/spec/stdlib/Puy.Serialization/README.md 7.1): the
// compiler makes the body of each instantiation from the rules of chapters 4 and 8. Shapes
// (a constant) is what the format can hold (7.3).
procedure SerialWrite<T>(const W: TSerialWriter; const V: T; Shapes: TSerialShapes);
procedure SerialRead<T>(const R: TSerialReader; var V: T; Shapes: TSerialShapes);
