Feature: Forms

  Scenario: Fill in a whole form
    Given I am on "/forms.html"
    When I fill in the form:
      | Full Name                       | Jane Smith       |
      | Email                           | jane@example.com |
      | Password                        | securepass123    |
      | Confirm Password                | securepass123    |
      | Country                         | United Kingdom   |
      | I agree to the Terms of Service | yes              |
    And I click the "Register" button
    Then the element "#output" should contain "jane@example.com"
    And the element "#output" should contain "uk"

  Scenario: A form that lacks something is not sent
    Given I am on "/forms.html"
    When I click the "Register" button
    Then the "Full Name" field should be invalid
    And the element "#output" should be empty

  Scenario: Check and uncheck
    Given I am on "/input/checkbox.html"
    When I check the "I agree to the terms" checkbox
    Then the "I agree to the terms" checkbox should be checked
    When I uncheck the "I agree to the terms" checkbox
    Then the "I agree to the terms" checkbox should not be checked
    When I check the "Option A" radio button
    Then the "Option C" radio button should not be checked

  Scenario: Select from a dropdown
    Given I am on "/forms.html"
    When I select "Germany" from the "Country" dropdown
    Then the "Country" dropdown should have the value "de"
    When I select these options from the "Interests" dropdown:
      | Science |
      | Music   |
    And I fill the "Bio" field with:
      """
      A software engineer
      from London.
      """
    Then the "Bio" field should contain "from London."

  Scenario: Upload a file
    Given I am on "/forms.html"
    When I upload "mocks/users.json" to the "Documents" field
    Then the "Documents" field should have the value "C:\fakepath\users.json"
