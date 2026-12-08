program TGuidSupports;

// Supports asking with a TGUID (objects.md 7.6): a variable, a typed constant, a string constant
// and the name of an interface converted to a TGUID; the interface found by its GUID must be the
// variable's interface or a descendant of it; an ancestor interface's GUID; a GUID no interface
// has, the empty GUID, two interfaces with the same GUID; class references; nil.

uses
  System.SysUtils;

type
  IAnimal = interface
    ['{11111111-0000-0000-0000-000000000001}']
    function Name: string;
  end;

  IDog = interface(IAnimal)
    ['{11111111-0000-0000-0000-000000000002}']
    procedure Bark;
  end;

  ICat = interface(IAnimal)
    ['{11111111-0000-0000-0000-000000000003}']
  end;

  // The same GUID as ICat
  ITwin = interface
    ['{11111111-0000-0000-0000-000000000003}']
  end;

  INoGuid = interface
  end;

  TDog = class(TInterfacedObject, IDog, INoGuid)
    function Name: string;
    procedure Bark;
  end;

  TTwin = class(TInterfacedObject, ITwin)
  end;

function TDog.Name: string;
begin
  Result := 'dog';
end;

procedure TDog.Bark;
begin
  WriteLn('  woof');
end;

const
  IID_IDog: TGUID = '{11111111-0000-0000-0000-000000000002}';

var
  A: IAnimal;
  D: IDog;
  C: ICat;
  G: TGUID;
  O: TObject;
  X: IInterface;
begin
  X := TDog.Create;
  G := IDog;
  WriteLn('variable: ', Supports(X, G));
  WriteLn('typed constant: ', Supports(X, IID_IDog));
  WriteLn('string constant: ', Supports(X, '{11111111-0000-0000-0000-000000000002}'));
  WriteLn('ancestor: ', Supports(X, TGUID.Create('{11111111-0000-0000-0000-000000000001}')));
  WriteLn('other: ', Supports(X, '{11111111-0000-0000-0000-000000000003}'));
  WriteLn('empty: ', Supports(X, TGUID.Empty));
  if Supports(X, G, D) then
    D.Bark;
  // IDog descends from IAnimal: the variable may be of an ancestor
  if Supports(X, G, A) then
    WriteLn('  as IAnimal: ', A.Name);
  // ICat's GUID is not implemented: C is nil
  C := nil;
  WriteLn('not implemented: ', Supports(X, '{11111111-0000-0000-0000-000000000003}', C), ' ',
    C = nil);
  // IAnimal's GUID is found, but IAnimal does not descend from IDog
  D := nil;
  WriteLn('not a descendant: ', Supports(X, '{11111111-0000-0000-0000-000000000001}', D), ' ',
    D = nil);
  // ITwin has ICat's GUID: a TTwin is asked for that GUID, so the 2-argument form finds ITwin,
  // but the variable of ICat is not ITwin's
  var T: IInterface := TTwin.Create;
  WriteLn('same GUID: ', Supports(T, ICat), ' ', Supports(T, '{11111111-0000-0000-0000-000000000003}'),
    ' ', Supports(T, '{11111111-0000-0000-0000-000000000003}', C));
  WriteLn('class reference: ', Supports(TDog, G), ' ', Supports(TTwin, G));
  O := nil;
  WriteLn('nil: ', Supports(O, G));
  X := nil;
  WriteLn('nil interface: ', Supports(X, G, D), ' ', D = nil);
end.
