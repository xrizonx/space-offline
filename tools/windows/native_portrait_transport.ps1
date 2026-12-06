# Exclusive Windows loopback transport; the persistent Rust worker owns routes,
# request validation and images. Typed binary I/O avoids PS array coercion.
$ErrorActionPreference = 'Stop'
Add-Type -Language CSharp -TypeDefinition @'
using System;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

public static class SpaceOfflinePortraitTransport {
    const int MaxRequest = 8192, MaxReply = 8*1024*1024+1024;
    static volatile bool closed;
    static string Quote(string value) {
        if (value == null) throw new ArgumentException("Missing worker argument");
        StringBuilder b = new StringBuilder("\"");
        int n=0;
        foreach(char c in value) {
            if(c=='\\') { n++; continue; }
            if(c=='"') b.Append('\\',2*n+1); else b.Append('\\',n);
            b.Append(c); n=0;
        }
        return b.Append('\\',2*n).Append('"').ToString();
    }
    static byte[] Exact(Stream stream,int n) {
        byte[] b=new byte[n]; int at=0;
        while(at<n) { int k=stream.Read(b,at,n-at); if(k==0) throw new EndOfStreamException("Worker frame truncated"); at+=k; }
        return b;
    }
    static byte[] Frame(Stream stream,int max) {
        byte[] h=Exact(stream,4);
        uint n=(uint)h[0]|((uint)h[1]<<8)|((uint)h[2]<<16)|((uint)h[3]<<24);
        if(n==0 || n>(uint)max) throw new InvalidDataException("Worker frame length");
        return Exact(stream,(int)n);
    }
    static void Send(Stream stream,byte[] b) {
        int n=b.Length;
        byte[] h={(byte)n,(byte)(n>>8),(byte)(n>>16),(byte)(n>>24)};
        stream.Write(h,0,4); stream.Write(b,0,b.Length); stream.Flush();
    }
    static T Bounded<T>(Func<T> work,int ms) {
        Task<T> task=Task.Factory.StartNew(work);
        Stopwatch sw=Stopwatch.StartNew();
        while(!task.IsCompleted) {
            if(closed) throw new OperationCanceledException("Portrait shutdown requested");
            if(sw.ElapsedMilliseconds>=ms) throw new TimeoutException("Portrait worker deadline");
            Thread.Sleep(25);
        }
        if(closed) throw new OperationCanceledException("Portrait shutdown requested");
        return task.GetAwaiter().GetResult();
    }
    static byte[] Header(NetworkStream stream) {
        // Read at most a full header plus one byte. Ignore no unframed
        // payload: Rust rejects a request containing trailing body bytes.
        byte[] buf=new byte[MaxRequest+1]; int n=0, scan=0;
        Stopwatch sw=Stopwatch.StartNew();
        while(n<buf.Length && sw.ElapsedMilliseconds<2000 && !closed) {
            if(!stream.DataAvailable) { Thread.Sleep(10); continue; }
            int k=stream.Read(buf,n,buf.Length-n); if(k==0) return null;
            n+=k;
            for(;scan+3<n;scan++) {
                if(buf[scan]==13&&buf[scan+1]==10&&buf[scan+2]==13&&buf[scan+3]==10) {
                    byte[] request=new byte[n]; Buffer.BlockCopy(buf,0,request,0,n); return request;
                }
            }
        }
        return null;
    }
    static void Error(NetworkStream s,string status) {
        byte[] b=Encoding.ASCII.GetBytes("HTTP/1.1 "+status+"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        try { s.Write(b,0,b.Length); } catch(IOException) {}
    }
    // Only fixed stage names and numeric codes: no local paths, request data or credentials.
    static void Report(string stage,Exception e) {
        SocketException socket=e as SocketException;
        string code=socket!=null ? " socket="+socket.SocketErrorCode : "";
        Console.Error.WriteLine("Portrait transport failed: stage="+stage+" type="+e.GetType().Name+" hresult=0x"+e.HResult.ToString("X8")+code);
    }
    public static int Run(string binary,string folder,string bundle,string world) {
        closed=false;
        Thread stop=new Thread(delegate() {
            try { Console.OpenStandardInput().ReadByte(); } catch(IOException) {} finally { closed=true; }
        });
        stop.IsBackground=true; stop.Start();
        Process worker=null; TcpListener listener=null;
        Stream input=null,output=null;
        string stage="worker-start";
        try {
            if(closed) return 0;
            ProcessStartInfo info=new ProcessStartInfo(binary);
            info.Arguments="portrait-roster-worker "+Quote(folder)+" "+Quote(bundle)+" "+Quote(world);
            info.UseShellExecute=false; info.CreateNoWindow=true;
            info.RedirectStandardInput=true; info.RedirectStandardOutput=true;
            worker=Process.Start(info);
            // Flush the text writer BEFORE obtaining the raw pipe. On .NET
            // Framework this may have already emitted a UTF-8 preamble.
            // The Rust roster handshake permits it once, not on any request.
            stage="worker-pipe";
            byte[] preamble=worker.StandardInput.Encoding.GetPreamble();
            if(preamble.Length!=0 && !(preamble.Length==3 && preamble[0]==0xef && preamble[1]==0xbb && preamble[2]==0xbf))
                throw new InvalidDataException("Unsupported worker stdin encoding preamble");
            worker.StandardInput.Flush();
            input=worker.StandardInput.BaseStream; output=worker.StandardOutput.BaseStream;
            stage="worker-handshake";
            byte[] ready=Bounded(delegate {
                Send(input,Encoding.ASCII.GetBytes("SO-PORTRAIT-2"));
                return Frame(output,128);
            },165000);
            if(Encoding.ASCII.GetString(ready)!="READY portrait-worker-2") throw new InvalidDataException("Worker readiness mismatch");
            if(closed) return 0;
            stage="exclusive-listener";
            listener=new TcpListener(IPAddress.Loopback,8091);
            listener.ExclusiveAddressUse=true; listener.Start(8);
            stage="readiness-publication";
            Console.WriteLine("READY 8091"); Console.Out.Flush();
            stage="http-listener";
            while(!closed&&!worker.HasExited) {
                if(!listener.Pending()) { Thread.Sleep(100); continue; }
                using(TcpClient client=listener.AcceptTcpClient()) {
                    client.ReceiveTimeout=2000; client.SendTimeout=2000;
                    using(NetworkStream stream=client.GetStream()) {
                        byte[] request;
                        try { request=Header(stream); }
                        catch(IOException) { continue; }
                        if(closed) break;
                        if(request==null) { Error(stream,"400 Bad Request"); continue; }
                        if(request.Length>MaxRequest) { Error(stream,"431 Request Header Fields Too Large"); continue; }
                        byte[] response;
                        try {
                            response=Bounded(delegate { Send(input,request); return Frame(output,MaxReply); },8000);
                        } catch(Exception e) {
                            if(closed) return 0;
                            Report("worker-exchange",e);
                            Error(stream,"503 Service Unavailable");
                            return 1; // Never reuse a possibly desynchronized pipe.
                        }
                        try { stream.Write(response,0,response.Length); stream.Flush(); }
                        catch(IOException) { /* Remote HTTP client went away. */ }
                    }
                }
            }
            if(!closed && worker.HasExited) { Console.Error.WriteLine("Portrait worker exited"); return 1; }
            return 0;
        } catch(Exception e) {
            if(closed && (e is OperationCanceledException || e is IOException || e is SocketException)) return 0;
            Report(stage,e);
            return 1;
        } finally {
            if(listener!=null) listener.Stop();
            if(worker!=null) {
                try { worker.StandardInput.Close(); } catch(IOException) {}
                if(!worker.WaitForExit(3000)) { worker.Kill(); worker.WaitForExit(3000); }
                if(output!=null) output.Dispose();
                worker.Dispose();
            }
        }
    }
}
'@
exit ([SpaceOfflinePortraitTransport]::Run($env:SPACE_OFFLINE_PORTRAIT_BINARY,$env:SPACE_OFFLINE_PORTRAIT_FOLDER,$env:SPACE_OFFLINE_PORTRAIT_BUNDLE,$env:SPACE_OFFLINE_PORTRAIT_WORLD))
