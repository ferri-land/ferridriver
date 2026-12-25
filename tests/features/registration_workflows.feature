Feature: Registration workflows
  Registration should preserve entered details and require valid details and consent.

  Background:
    Given Salama has filled the required registration details

  Scenario: Submit a registration without opting into the newsletter
    When I submit the registration
    Then the registration receipt contains:
      | fullname | Salama Ashoush      |
      | email    | salama@example.com |
      | country  | de                 |
      | terms    | on                 |
      | contact  | email              |
    And the registration does not subscribe to the newsletter

  Scenario: Submit optional preferences with the registration
    When I check the "Subscribe to newsletter" checkbox
    And I check the "Phone" radio button
    And I fill the "Phone" field with "+1 555 0100"
    And I fill the "Bio" field with "Building browser tools."
    And I submit the registration
    Then the registration receipt contains:
      | fullname   | Salama Ashoush          |
      | email      | salama@example.com     |
      | newsletter | on                     |
      | contact    | phone                  |
      | phone      | +1 555 0100            |
      | bio        | Building browser tools. |

  Scenario: Withdraw consent and recover without losing entered details
    When I uncheck the "I agree to the Terms of Service" checkbox
    And I submit the registration
    Then the registration is blocked by the "I agree to the Terms of Service" checkbox
    And the "Full Name" field should have the value "Salama Ashoush"
    And the "Email" field should have the value "salama@example.com"
    When I check the "I agree to the Terms of Service" checkbox
    And I submit the registration
    Then the registration receipt contains:
      | fullname | Salama Ashoush      |
      | email    | salama@example.com |
      | terms    | on                 |

  Scenario Outline: Correct invalid details and submit the same form
    When I fill the "<field>" field with "<invalid>"
    And I submit the registration
    Then the registration is blocked by the "<field>" field
    And the "Country" dropdown should have the value "de"
    When I fill the "<field>" field with "<valid>"
    And I submit the registration
    Then the registration receipt contains:
      | fullname | Salama Ashoush      |
      | email    | salama@example.com |

    Examples:
      | field     | invalid    | valid               |
      | Email     | not-email  | salama@example.com  |
      | Full Name |            | Salama Ashoush      |

  Scenario: Reset clears the draft and restores default preferences
    When I check the "Subscribe to newsletter" checkbox
    And I check the "Phone" radio button
    And I click the "Reset" button
    Then the "Full Name" field should be empty
    And the "Email" field should be empty
    And the "Password" field should be empty
    And the "Confirm Password" field should be empty
    And the "Country" dropdown should have the value ""
    And the "I agree to the Terms of Service" checkbox should not be checked
    And the "Subscribe to newsletter" checkbox should not be checked
    And the "Email" radio button should be checked
    When I submit the registration
    Then the registration is blocked by the "Full Name" field
