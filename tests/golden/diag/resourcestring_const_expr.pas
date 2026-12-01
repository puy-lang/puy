program ResourceStringConstExpr;

// A `resourcestring` is looked up at run time, so it is not a constant expression
// (semantics.md 3.6; E0779 at the `resourcestring`): the value of an untyped and a typed
// constant, an operand and the argument of `Length` in a constant, the value of another
// `resourcestring`, a field of a record constant, the initial value of a global variable, a
// bound of an array and of a subrange, the value of an enumerated value, a default parameter
// value, a local and an inline constant, a `case` label and the argument of an attribute. A use
// outside constant expressions (the initial value of an inline variable) is fine.

type
  NoteAttribute = class(TCustomAttribute)
  public
    constructor Create(const Text: string);
  end;

  TPair = record
    Name: string;
    Code: Integer;
  end;

constructor NoteAttribute.Create(const Text: string);
begin
end;

resourcestring
  SHello = 'Hello';
  SWorld = 'World';

const
  CUntyped = SHello;
  CTyped: string = SWorld;
  CJoined = 'Say: ' + SHello;
  CLength = Length(SHello);
  CPair: TPair = (Name: SHello; Code: 1);

resourcestring
  SGreeting = SHello + ', ' + SWorld;

var
  G: string = SHello;
  Counts: array[0..Length(SWorld)] of Integer;

type
  TSmall = 0..Length(SHello);
  TLevel = (lvLow = Length(SWorld), lvHigh);

  [Note(SHello)] TNoted = class
  end;

procedure Greet(const Name: string = SWorld);
const
  CLocal = SHello;
begin
  const CInline = SWorld;
  var Text := SHello;
  WriteLn(Text, ', ', Name, CLocal, CInline);
end;

procedure Check(const S: string);
begin
  case S of
    SHello: WriteLn('hello');
  end;
end;

begin
  Greet;
  Check(SHello);
end.
