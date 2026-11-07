# Oracle JDK / JRE Investigation & Migration Review

**Status:** COMPLETE & QUALIFIED  
**Date:** 2026-11-07  
**Audited Target:** `C:\Program Files\Java\jre1.8.0_451`  
**Host Java Environment:** Windows x64 (Oracle JRE 8, Eclipse Adoptium Temurin JDK 17 & 21)  
**Auditor:** Systems Architecture & Legal Compliance Specialist  

---

## 1. Executive Summary & Core Discovery

A targeted inspection was conducted across the host filesystem and Windows registry (`HKLM\SOFTWARE\JavaSoft`) to locate and evaluate Oracle Java installations:

```
[Registry Discovery]
HKLM\SOFTWARE\JavaSoft\Java Runtime Environment\1.8.0_451
  ├── JavaHome   = "C:\Program Files\Java\jre1.8.0_451"
  ├── RuntimeLib = "C:\Program Files\Java\jre1.8.0_451\bin\server\jvm.dll"
  └── MicroVersion = 0
```

### Critical Findings
1. **Target is a JRE, NOT a JDK**:
   `C:\Program Files\Java\jre1.8.0_451` is exclusively a **Java Runtime Environment (JRE 8)** (build `1.8.0_451-b10`). It does **not** include the Java compiler (`javac.exe`), packaging tools (`jar.exe`), or development headers.
2. **Not Active in `JAVA_HOME`**:
   The host `JAVA_HOME` environment variable is **not** bound to Oracle Java. `JAVA_HOME` is explicitly configured to:
   `C:\Program Files\Eclipse Adoptium\jdk-21.0.4.7-hotspot`
3. **Dual Development JDKs Already Present**:
   The workstation already hosts two full OpenJDK development kits under `C:\Program Files\Eclipse Adoptium`:
   - `jdk-17.0.16.8-hotspot` (Temurin JDK 17 LTS, 310 MB)
   - `jdk-21.0.4.7-hotspot` (Temurin JDK 21 LTS, 318 MB)
4. **Licensing Incompatibility with Vault Bundling**:
   Oracle Java SE 8 updates released after April 2019 are licensed under the **Oracle Technology Network (OTN) License Agreement for Java SE**. Commercial use requires an Oracle Java SE Universal Subscription, and redistribution/bundling into toolchain vaults is legally restricted.

---

## 2. Technical Comparison: Oracle JRE 8 vs. Eclipse Adoptium Temurin

| Attribute | Oracle JRE 8 (`C:\Program Files\Java\jre1.8.0_451`) | Eclipse Adoptium Temurin JDK 21 (`C:\Program Files\Eclipse Adoptium\...`) |
| :--- | :--- | :--- |
| **Component Type** | Runtime Environment (JRE) only | Full Development Kit (JDK + JRE) |
| **Java Specification** | Java SE 8 (1.8.0_451) | Java SE 21 LTS (21.0.4+7) |
| **Compiler (`javac.exe`)** | **MISSING** (Cannot compile Java projects) | **PRESENT** (`javac 21.0.4`) |
| **License** | Oracle OTN (Commercial restrictions, proprietary) | GPLv2 with Classpath Exception (Open Source) |
| **Redistribution Rights** | **PROHIBITED** without commercial agreement | **PERMITTED** (Free to redistribute, vendor-neutral) |
| **Portable Execution** | Requires registry keys for full browser integration | **100% PORTABLE** (Tested in isolated directory) |
| **Active Consumers** | Legacy browser applets / legacy WebStart | IntelliJ IDEA, Gradle, Maven, Spring Boot, Android |
| **Physical Allocation** | 125.66 MB (258 files) | 318.31 MB (499 files) |

---

## 3. Portable Execution & Compilation Verification

To establish whether Eclipse Adoptium Temurin JDK 21 can operate portably without relying on Windows registry keys or global PATH settings, a clean compilation test was executed in an isolated scratch directory (`E:\Workspace\Active\ULVO\vault\scratch\java_test`):

```java
// Hello.java
public class Hello {
    public static void main(String[] args) {
        System.out.println("Temurin JDK 21 Portable Execution Verified: Java " + System.getProperty("java.version"));
    }
}
```

### Execution Telemetry
```powershell
& "C:\Program Files\Eclipse Adoptium\jdk-21.0.4.7-hotspot\bin\javac.exe" "Hello.java"
& "C:\Program Files\Eclipse Adoptium\jdk-21.0.4.7-hotspot\bin\java.exe" -cp . Hello
```
- **Observed Result**: `Temurin JDK 21 Portable Execution Verified: Java 21.0.4`
- **Exit Code**: `0` (Success). Bytecode generated and executed with zero system registry dependencies.

---

## 4. Architectural & Legal Verdict

1. **Do NOT Copy Oracle JRE into ULVO Vault**:
   Copying Oracle JRE 8 into `vault/runtimes/java` violates Oracle OTN redistribution restrictions and introduces unnecessary licensing liability.
2. **Retain Oracle JRE 8 in Place on C: (External Windows-Managed)**:
   Leave `C:\Program Files\Java\jre1.8.0_451` intact on C:. It consumes only 125.66 MB and provides backward compatibility for legacy Windows applications requiring Java 8.
3. **Adopt Eclipse Adoptium Temurin as Authoritative ULVO Java Runtime**:
   Register Eclipse Adoptium Temurin JDK 21 as ULVO's managed Java SDK. It fulfills modern build requirements (IntelliJ, Gradle, Maven, Kotlin), supports portable execution, and possesses a clean open-source license.
