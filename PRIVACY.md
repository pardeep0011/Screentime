# Privacy policy

## Summary

ScreenTime is a local-first Windows application. Its purpose is to record screen-time information on the computer where it runs. The current source does not implement an account system, telemetry endpoint, analytics service, cloud synchronization or upload of usage history.

## Information processed

While running, ScreenTime processes:
- The executable name of the application in the foreground.
- The readable executable path when Windows permits access to it.
- Keyboard/mouse idle time and lock/sleep-related state used to determine when the user is away.
- Local date and hour information used to organize records.
- Network interface byte counters for supported physical adapters, when internet tracking is enabled.
- User-configured limits, categories, colours and preferences.

The app name/path and usage durations are saved locally as usage records. Network counters are aggregated for the PC; the app does not attribute network traffic to individual applications.

## Where data is stored

Usage data and settings are stored under:

`%LOCALAPPDATA%\ScreenTime\`

CSV and JSON exports are created in:

`Documents\ScreenTime Exports\`

The user can remove the local data directory after quitting ScreenTime to erase stored history and settings. Exported files must be deleted separately.

## Network behavior

The network-usage feature reads byte counters exposed by Windows network-interface APIs. This is local system information, not an outbound connection.

The application source does not implement telemetry or upload usage records. The Windows installer includes Microsoft's Visual C++ Redistributable installer as a runtime dependency; that Microsoft installer may perform its own installation/update operations.

## Scope and caveats

This policy describes the supplied v0.3.0 source. It does not cover future versions, modified builds, third-party repackaging, or the behavior of Windows itself. Review the source code and the installer you download if you need to independently verify a build.

Questions or privacy concerns can be reported through the repository's GitHub Issues.
