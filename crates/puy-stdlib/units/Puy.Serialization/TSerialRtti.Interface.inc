type
  // How a value of TJSONValue (or a descendant) is written and read: Puy.Json gives these to
  // TSerialRtti when the program has it (docs/spec/stdlib/Puy.Json/README.md 3).
  TSerialJsonWrite = procedure(const W: TSerialWriter; const V: TObject);
  TSerialJsonRead = function(
    const R: TSerialReader;
    StaticClass: TClass;
    out V: TObject
  ): Boolean;

  // The typed conversion through RTTI (docs/spec/stdlib/Puy.Serialization/README.md 9): the
  // fields and properties of the actual class, read with System.Rtti, written and read by the
  // same rules and in the same order as the code the compiler generates for SerialWrite<T> and
  // SerialRead<T>. Two differences only: Write writes the top-level instance as its actual
  // class, and a type that cannot be written is an ESerializationError at run time.
  TSerialRtti = class sealed
  public
    // Set by Puy.Json when the program has it (not meant to be set by hand)
    class var
      JsonWrite: TSerialJsonWrite;
    class var
      JsonRead: TSerialJsonRead;
    class procedure Write(const W: TSerialWriter; const V: TValue); static;
    class function Read(const R: TSerialReader; AType: TRttiType): TValue; static;
    class procedure ReadInto(const R: TSerialReader; const Target: TObject); static;
  end;
