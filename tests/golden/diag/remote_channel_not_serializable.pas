program RemoteChannelNotSerializable;

// TRemoteChannel<T> sends its values as CBOR, so a T that cannot be serialized is rejected at
// the type argument the program wrote, as for TCbor.Serialize<T>.
uses
  System.SysUtils, System.Classes, Puy.IO.Channels;

type
  TJob = record
    Name: string;
    Callback: TProc;
  end;

begin
  var Jobs := TRemoteChannel<TJob>.Create(TMemoryStream.Create);
  Jobs.Close;
end.
