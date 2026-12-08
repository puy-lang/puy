program StdlibReachedClasses;

// The classes of the standard library whose virtual method bodies are analyzed
// (units.md 6.1, M5-266): one only a library routine names (the exception StrToInt raises),
// the instantiation only a generic body makes (the keys of a dictionary), and a class only the
// type information reaches (the type of a field of a class found by name)

uses System.SysUtils, System.Classes, System.Rtti, System.Generics.Collections;

type
  TBox = class
  public
    Stream: TStringStream;
  end;

var
  D: TDictionary<string, Integer>;
  K: string;
  Ctx: TRttiContext;
  T: TRttiType;
  F: TRttiField;
begin
  try
    WriteLn(StrToInt('x'));
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.ToString);
  end;
  D := TDictionary<string, Integer>.Create;
  D.Add('a', 1);
  for K in D.Keys do
    WriteLn(K);
  D.Free;
  T := Ctx.FindType('StdlibReachedClasses.TBox');
  for F in T.GetFields do
    WriteLn(F.Name, ': ', F.FieldType.Name, ' ', F.FieldType.IsInstance);
end.
