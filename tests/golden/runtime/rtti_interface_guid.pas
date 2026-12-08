program RttiInterfaceGuid;

// RTTI returns the declared GUID in byte order and distinguishes an explicitly zero GUID
// from a missing GUID. The zero GUID is a valid value but never matches a GUID lookup.

uses System.Rtti, System.SysUtils;

type
  IFoo = interface
    ['{919108F7-52D1-4320-9BAC-F847DB4148A8}']
  end;
  IWithoutGuid = interface
  end;
  IZeroGuid = interface
    ['{00000000-0000-0000-0000-000000000000}']
  end;
  TZeroGuidObject = class(TInterfacedObject, IZeroGuid)
  end;

begin
  var Context := TRttiContext.Create;
  var T := TRttiInterfaceType(Context.GetType(TypeInfo(IFoo)));
  WriteLn(T.GUID.ToString, ' ', T.HasGUID);
  WriteLn(IsEqualGUID(T.GUID, IFoo));
  T := TRttiInterfaceType(Context.GetType(TypeInfo(IWithoutGuid)));
  WriteLn(T.GUID.ToString, ' ', T.HasGUID);
  T := TRttiInterfaceType(Context.GetType(TypeInfo(IZeroGuid)));
  WriteLn(T.GUID.ToString, ' ', T.HasGUID);
  var G: TGUID;
  G := IZeroGuid;
  WriteLn(IsEqualGUID(G, TGUID.Empty));
  var Obj: IInterface := TZeroGuidObject.Create;
  WriteLn(Supports(Obj, IZeroGuid), ' ', Supports(Obj, G));
end.
