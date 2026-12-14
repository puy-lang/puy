unit Puy.Runtime;

interface

type
  TMemoryTypeUsage = record
    TypeName: string;
    Count: Int64;
    Bytes: Int64;
  end;

  TMemory = record
  private
    class function GetUsed: Int64; static;
    class function GetPeak: Int64; static;
    class function GetLimit: Int64; static;
    class function GetAvailable: Int64; static;
    class function GetIsolateUsed: Int64; static;
    class function GetIsolatePeak: Int64; static;
    class function GetIsolateLimit: Int64; static;
  public
    class property Used: Int64 read GetUsed;
    class property Peak: Int64 read GetPeak;
    class property Limit: Int64 read GetLimit;
    class property Available: Int64 read GetAvailable;
    class property IsolateUsed: Int64 read GetIsolateUsed;
    class property IsolatePeak: Int64 read GetIsolatePeak;
    class property IsolateLimit: Int64 read GetIsolateLimit;
    class procedure ResetIsolatePeak; static;
    class procedure SetIsolateLimit(Bytes: Int64); static;
    class procedure SetLimit(Bytes: Int64); static;
    class function LiveTypes: TArray<TMemoryTypeUsage>; static;
  end;

  // The tasks of the isolate (docs/spec/stdlib/Puy.Runtime/README.md 3).
  TTaskStats = record
  private
    class function GetAbandonedOperations: Int64; static;
    class function GetTaskCount: Integer; static;
  public
    class property AbandonedOperations: Int64 read GetAbandonedOperations;
    class property TaskCount: Integer read GetTaskCount;
    class function Dump: string; static;
  end;

  // Where the value of a runtime setting came from, lowest priority first
  // (docs/spec/stdlib/Puy.Runtime/README.md 5.1).
  TRuntimeSettingSource = (rsDefault, rsConfig, rsEnvironment, rsArgument, rsApi);

  TRuntimeSetting = record
    Name: string;
    Value: string;
    Source: TRuntimeSettingSource;
  end;

  // The runtime information at one time (docs/spec/stdlib/Puy.Runtime/README.md 5).
  TRuntimeSnapshot = record
    SchemaVersion: Integer;
    Runtime: record
      Version: string;
      Target: string;
      Build: string;
    end;
    Settings: TArray<TRuntimeSetting>;
    Tls: record
      Available: Boolean;
      Store: string;
      Added: TArray<string>;
      Excluded: TArray<string>;
      BlocklistVersion: string;
      BlocklistFiles: TArray<string>;
    end;
    Process: record
      MemoryUsed, MemoryPeak, MemoryLimit: Int64;
      Isolates: Integer;
    end;
    Isolate: record
      Id: Int64;
      MemoryUsed, MemoryPeak, MemoryLimit: Int64;
      Tasks: Integer;
      AbandonedOperations: Int64;
    end;
    Logging: record
      Level, Format, Output: string;
    end;
  end;

  // Whether the program was built for debugging or for release
  // (docs/spec/stdlib/Puy.Runtime/README.md 6).
  TBuildKind = (bkDebug, bkRelease);

  // How the running program was built (docs/spec/stdlib/Puy.Runtime/README.md 6).
  TBuildInfo = record
    Kind: TBuildKind;
    PackageName: string;
    PackageVersion: string;
    ProgramName: string;
    ToolchainVersion: string;
    ToolchainCommit: string;
    ToolchainDirty: Boolean;
  end;

  // The runtime itself (docs/spec/stdlib/Puy.Runtime/README.md 4-7).
  TRuntime = record
  public
    class function Version: string; static;
    class function Snapshot: TRuntimeSnapshot; static;
    class function SnapshotJson: string; static;
    class function BuildInfo: TBuildInfo; static;
    class function SelfCommand: TArray<string>; static;
  end;

implementation

uses
  Puy.Runtime.Native,
  System.SysUtils;

class function TRuntime.Version: string;
begin
  Result := Puy.Runtime.Native.Version;
end;

class function TRuntime.Snapshot: TRuntimeSnapshot;
begin
  var Info := Puy.Runtime.Native.Snapshot;
  Result := Default(TRuntimeSnapshot);
  Result.SchemaVersion := Info.SchemaVersion;
  Result.Runtime.Version := Info.Version;
  Result.Runtime.Target := Info.Target;
  Result.Runtime.Build := Info.Build;
  SetLength(Result.Settings, Length(Info.Settings));
  for var I := 0 to High(Info.Settings) do
  begin
    Result.Settings[I].Name := Info.Settings[I].Name;
    Result.Settings[I].Value := Info.Settings[I].Value;
    Result.Settings[I].Source := TRuntimeSettingSource(Info.Settings[I].Source);
  end;
  Result.Tls.Available := Info.TlsAvailable;
  Result.Tls.Store := Info.TlsStore;
  Result.Tls.Added := Info.TlsAdded;
  Result.Tls.Excluded := Info.TlsExcluded;
  Result.Tls.BlocklistVersion := Info.TlsBlocklistVersion;
  Result.Tls.BlocklistFiles := Info.TlsBlocklistFiles;
  Result.Process.MemoryUsed := Info.ProcessMemoryUsed;
  Result.Process.MemoryPeak := Info.ProcessMemoryPeak;
  Result.Process.MemoryLimit := Info.ProcessMemoryLimit;
  Result.Process.Isolates := Info.ProcessIsolates;
  Result.Isolate.Id := Info.IsolateId;
  Result.Isolate.MemoryUsed := Info.IsolateMemoryUsed;
  Result.Isolate.MemoryPeak := Info.IsolateMemoryPeak;
  Result.Isolate.MemoryLimit := Info.IsolateMemoryLimit;
  Result.Isolate.Tasks := Info.IsolateTasks;
  Result.Isolate.AbandonedOperations := Info.IsolateAbandonedOperations;
  Result.Logging.Level := Info.LogLevel;
  Result.Logging.Format := Info.LogFormat;
  Result.Logging.Output := Info.LogOutput;
end;

class function TRuntime.SnapshotJson: string;
begin
  Result := Puy.Runtime.Native.SnapshotJson;
end;

class function TRuntime.BuildInfo: TBuildInfo;
begin
  var Info := Puy.Runtime.Native.BuildInfo;
  Result := Default(TBuildInfo);
  if Info.Release then
    Result.Kind := TBuildKind.bkRelease
  else
    Result.Kind := TBuildKind.bkDebug;
  Result.PackageName := Info.PackageName;
  Result.PackageVersion := Info.PackageVersion;
  Result.ProgramName := Info.ProgramName;
  Result.ToolchainVersion := Info.ToolchainVersion;
  Result.ToolchainCommit := Info.ToolchainCommit;
  Result.ToolchainDirty := Info.ToolchainDirty;
end;

class function TRuntime.SelfCommand: TArray<string>;
begin
  Result := Puy.Runtime.Native.SelfCommand;
end;

class function TTaskStats.GetAbandonedOperations: Int64;
begin
  Result := TaskStat(0);
end;

class function TTaskStats.GetTaskCount: Integer;
begin
  Result := TaskStat(1);
end;

class function TTaskStats.Dump: string;
begin
  Result := TaskDump;
end;

class function TMemory.GetUsed: Int64;
begin
  Result := ProcessUsed;
end;

class function TMemory.GetPeak: Int64;
begin
  Result := ProcessPeak;
end;

class function TMemory.GetLimit: Int64;
begin
  Result := ProcessLimit;
end;

class function TMemory.GetAvailable: Int64;
begin
  Result := ProcessAvailable;
end;

class function TMemory.GetIsolateUsed: Int64;
begin
  Result := Puy.Runtime.Native.IsolateUsed;
end;

class function TMemory.GetIsolatePeak: Int64;
begin
  Result := Puy.Runtime.Native.IsolatePeak;
end;

class function TMemory.GetIsolateLimit: Int64;
begin
  Result := Puy.Runtime.Native.IsolateLimit;
end;

class procedure TMemory.ResetIsolatePeak;
begin
  Puy.Runtime.Native.ResetIsolatePeak;
end;

// The isolate's limit cannot be raised above the one it was started with: the VM raises
// EInvalidOperation (docs/spec/isolates.md 15.4)
class procedure TMemory.SetIsolateLimit(Bytes: Int64);
begin
  if Bytes < 0 then
    raise EArgumentOutOfRangeException.Create(
      'TMemory.SetIsolateLimit: ' + IntToStr(Bytes) +
          ' is negative'
    );
  IsolateSetLimit(Bytes);
end;

// The host may refuse: ENotSupportedException (docs/spec/isolates.md 15.4)
class procedure TMemory.SetLimit(Bytes: Int64);
begin
  if Bytes < 0 then
    raise EArgumentOutOfRangeException.Create(
      'TMemory.SetLimit: ' + IntToStr(Bytes) +
          ' is negative'
    );
  ProcessSetLimit(Bytes);
end;

class function TMemory.LiveTypes: TArray<TMemoryTypeUsage>;
begin
  var Usage := Puy.Runtime.Native.LiveTypes;
  SetLength(Result, Length(Usage));
  for var I := 0 to High(Usage) do
  begin
    Result[I].TypeName := Usage[I].TypeName;
    Result[I].Count := Usage[I].Count;
    Result[I].Bytes := Usage[I].Bytes;
  end;
end;

end.
