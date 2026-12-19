program RpcEndpointNotSerializable;

// TRpcEndpoint sends requests and responses as CBOR, so a type argument of Call that cannot be
// serialized is rejected where the program wrote it, as for TCbor.Serialize<T>.
uses
  System.SysUtils, System.Classes, Puy.IO.Rpc;

type
  TJob = record
    Name: string;
    Callback: TProc;
  end;

begin
  var Rpc := TRpcEndpoint.Create(TMemoryStream.Create);
  WriteLn(Rpc.Call<TJob, Integer>('run', Default(TJob)));
end.
