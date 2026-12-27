// Find functions, set gp, decompile everything. args: gpHex outDir ovlSizeHex
import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.*;
import ghidra.program.model.address.*;
import ghidra.program.model.lang.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.symbol.*;
import java.io.*;
import java.math.BigInteger;
import java.util.*;
import java.util.concurrent.*;
public class DumpAll extends GhidraScript {
  Address A(long x){ return toAddr(x & 0xffffffffL); }
  void fn(long a) throws Exception {
    if (a % 4 != 0 || !currentProgram.getMemory().contains(A(a))) return;
    if (getFunctionContaining(A(a)) != null) return;
    disassemble(A(a));
    if (getInstructionAt(A(a)) != null) createFunction(A(a), null);
  }
  public void run() throws Exception {
    String[] g = getScriptArgs();
    long lo = 0x80010000L, bss = 0x8007e800L, ov = 0x80097f44L, hi = ov + Long.parseLong(g[2], 16);
    Register gp = currentProgram.getRegister("gp");
    currentProgram.getProgramContext().setValue(gp, A(lo), A(hi - 1), new BigInteger(g[0], 16));
    fn(0x8005b62cL);
    for (String l : java.nio.file.Files.readAllLines(new File(g[1], "starts.txt").toPath())) {
      Address a = A(Long.parseLong(l.trim(), 16));
      disassemble(a);
      if (getInstructionAt(a) != null && getFunctionAt(a) == null) createFunction(a, null);
    }
    for (String l : java.nio.file.Files.readAllLines(new File(g[3]).toPath())) {
      String[] c = l.split("\t"); Function f = getFunctionAt(A(Long.parseLong(c[0], 16)));
      if (f != null && f.getName().startsWith("FUN_")) f.setName(c[1], SourceType.USER_DEFINED);
    }
    analyzeAll(currentProgram);
    File out = new File(g[1]);
    List<Function> fs = new ArrayList<>();
    for (Function f : currentProgram.getFunctionManager().getFunctions(true)) fs.add(f);
    PrintWriter idx = new PrintWriter(new File(out, "functions.tsv")), asm = new PrintWriter(new File(out, "all.s"));
    for (Function f : fs) {
      StringBuilder c = new StringBuilder();
      for (Function k : f.getCallingFunctions(monitor)) c.append(k.getName()).append(' ');
      idx.println(f.getEntryPoint() + "\t" + f.getName() + "\t" + f.getBody().getNumAddresses() + "\t" + c.toString().trim());
      asm.println("\n" + f.getName() + ":");
      for (Instruction i : currentProgram.getListing().getInstructions(f.getBody(), true)) asm.println(i.getAddress() + "  " + i);
    }
    idx.close(); asm.close();
    int n = 6; ExecutorService ex = Executors.newFixedThreadPool(n);
    String[] res = new String[fs.size()]; List<Future<?>> q = new ArrayList<>();
    for (int t = 0; t < n; t++) { final int t0 = t; q.add(ex.submit(() -> {
      DecompInterface d = new DecompInterface(); d.openProgram(currentProgram);
      for (int i = t0; i < fs.size(); i += n) {
        DecompileResults r = d.decompileFunction(fs.get(i), 30, monitor);
        res[i] = r.decompileCompleted() ? r.getDecompiledFunction().getC() : "/* FAILED " + fs.get(i).getName() + " " + r.getErrorMessage() + " */\n";
      } d.dispose(); })); }
    for (Future<?> f : q) f.get(); ex.shutdown();
    PrintWriter w = new PrintWriter(new File(out, "all.c")); int bad = 0;
    for (int i = 0; i < res.length; i++) { w.println("// ==== " + fs.get(i).getEntryPoint()); w.println(res[i]); if (res[i].contains("FAILED")) bad++; }
    w.close(); println("DUMPED " + fs.size() + " functions, failed " + bad);
  }
}
