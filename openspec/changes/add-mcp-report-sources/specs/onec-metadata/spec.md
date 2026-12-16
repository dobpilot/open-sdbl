## ADDED Requirements

### Requirement: Decode external processor resources
The core SHALL distinguish the measured external processor descriptor from an external report and preserve the bounded descriptor, module, form and template decoding rules.

#### Scenario: Processor identity
- **WHEN** a supported EPF is supplied
- **THEN** its resources are rooted at ВнешняяОбработка with their declared names and readable BSL and template streams
