// puy-test: test-ext
// No instance of an extension class without its Rust value (`docs/spec/extensions.md` 2.2,
// 2.3): through a class reference an extension class raises `EInvalidCast`, with or without a
// `native` constructor or methods; an ordinary class, sealed or not, is made as before. `Invoke`
// of the inherited `Create` is refused the same, and `Invoke` of a `native` constructor and
// `T.Create` call the Rust function.
program ExtClassReference;

uses System.SysUtils, System.Rtti, TestExt;

type
  TRefClass = class of TRefObject;
  TOpen = class(TRefObject)
  end;
  TShut = class sealed(TRefObject)
  end;
  TMaker<T: class, constructor> = class
    class function Make: T; static;
  end;

class function TMaker<T>.Make: T;
begin
  Result := T.Create;
end;

procedure ByReference(R: TRefClass);
begin
  try
    var O := R.Create;
    WriteLn(O.ClassName, ' made');
  except
    on E: EInvalidCast do
      WriteLn(E.Message);
  end;
end;

procedure ByInvoke(R: TClass; Info: PTypeInfo; const Args: array of TValue);
begin
  try
    var Ctx := TRttiContext.Create;
    var V := Ctx.GetType(Info).GetMethod('Create').Invoke(R, Args);
    WriteLn(V.AsObject.ClassName, ' made');
  except
    on E: Exception do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

procedure Use;
begin
  ByReference(TOpen);
  ByReference(TShut);
  ByReference(TTicket);
  ByReference(TToken);
  ByReference(TCounter);
  ByReference(TGauge);
  ByInvoke(TShut, TypeInfo(TShut), []);
  ByInvoke(TTicket, TypeInfo(TTicket), []);
  ByInvoke(TToken, TypeInfo(TToken), []);
  ByInvoke(TGauge, TypeInfo(TGauge), []);
  ByInvoke(TCounter, TypeInfo(TCounter), [3]);
  WriteLn(TGauge.Create.Level, ' ', TMaker<TGauge>.Make.Level);
end;

begin
  Use;
  WriteLn('live ', TCounter.Live);
end.
