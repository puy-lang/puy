program GuidErrors;

// The diagnostics of the TGUID values the compiler makes (stdlib/System/TGUID.md 4, objects.md
// 7.1, 7.6): the name of an interface without a GUID used as a value and a string constant that is
// not a GUID in braces (E0750), a string that is not a constant and an interface name used as a
// value of another type (E0702), and Supports with a TGUID whose variable is not an interface, or
// with a string variable (E0702).

uses
  System.SysUtils;

type
  INoGuid = interface
  end;

  IFoo = interface
    ['{6F9619FF-8B86-D011-B42D-00C04FC964FF}']
  end;

  TFoo = class(TRefObject, IFoo)
  end;

const
  Bad: TGUID = '{6F9619FF-8B86-D011-B42D-00C04FC964F}';

var
  G: TGUID;
  S: string;
  I: Integer;
  O: TFoo;
  B: Boolean;
begin
  S := '{6F9619FF-8B86-D011-B42D-00C04FC964FF}';
  O := TFoo.Create;
  G := INoGuid;
  G := 'not a guid';
  G := S;
  I := IFoo;
  B := Supports(O, G, I);
  B := Supports(O, S);
  B := Supports(O, '6F9619FF-8B86-D011-B42D-00C04FC964FF');
  B := Supports(O, INoGuid);
  WriteLn(B, I, G.D1, Bad.D1);
end.
